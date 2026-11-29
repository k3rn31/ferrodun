# Architecture overview

This section describes how the running Ferrodun server (`mudd`) is built
today. For design rationale, see the crate docs and `SPEC.md`.

## Per-tenant isolated stacks

`mudd` is a multi-tenant binary. Each configured tenant gets its own stack:
its own database, its own in-memory world, and its own TCP listener. There
is no shared database and no tenant column anywhere, so a query cannot reach
across tenants. Each tenant has a gateway task, which owns the listener, and
a world task, which owns the tick loop, connected by an internal channel.

## Tick-driven engine

Each tenant's world advances on a fixed 20 Hz (50 ms) tick. Player commands
are dispatched against a read-only snapshot of the world as they arrive.
Their effects are queued and applied on the next tick, so everything in a
tenant happens on a single, deterministic timeline.

## Durable state, rebuilt in memory on boot

Accounts, puppets, and world state live entirely in the tenant's database.
The in-memory world is not persisted; the process rebuilds it from the
database every time it boots. Together with fail-stop behavior (below), this
means recovering from a fault is a matter of restarting the process.

## Fail-stop supervision

`mudd` does not try to recover from an unrecoverable error in place. A
fault in any tenant's task (a database write failure, a lost internal
channel, or a panic) ends the process instead of letting it continue in a
state that may be inconsistent. Operators run `mudd` under a supervisor
(systemd, a container restart policy) that restarts it.

## Components

```mermaid
flowchart LR
    C[Telnet client] --> N["mud-net<br/>telnet · framing · rate-limit"]
    N --> G["mud-gateway<br/>session routing"]
    G --> E["mud-engine<br/>pipeline · builtins · render"]
    E --> Core["mud-core<br/>world · entities · scheduler · text"]
    E --> W["mud-world<br/>tenant config · rooms · regions · palette"]
    E --> DB[("mud-db<br/>accounts · puppets · state")]
```

- `mud-net` is the sans-IO protocol layer: the telnet state machine, a
  per-session output renderer that compiles styled text to ANSI for the
  client (see [Rendering & color](rendering.md)), and rate limiting. It owns
  no socket; the gateway drives it.
- `mud-gateway` accepts telnet connections and routes each session to its
  tenant's world over an internal channel.
- `mud-engine` is the command pipeline. It resolves a session's caller,
  parses and lock-checks input, dispatches built-in command handlers, and
  renders replies.
- `mud-core` is the domain: the entity arena, the tick scheduler, room and
  region primitives, and styled text.
- `mud-world` holds a tenant's static content (its config, rooms, regions,
  and color palette) as loaded from disk.
- `mud-db` is persistence: one physically separate database per tenant,
  holding accounts, puppets, and durable world state.

## See also

- [Engine & the tick loop](engine.md): the fixed-tick scheduler and the
  command pipeline in detail.
- [Sessions & login](sessions.md): the connection lifecycle and the login
  state machine.
- [Rendering & color](rendering.md): how styled text is written, compiled,
  and delivered to a player's terminal.
- [Internationalization](i18n.md): the `t!` message-key macro and why only
  English is available.
