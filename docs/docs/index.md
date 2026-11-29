# Ferrodun

Ferrodun is a pure-Rust MUD/MU\* engine. A `mudd` process serves one or
more tenants over telnet. Each tenant is an isolated stack with its own
database and its own hand-authored world, loaded from plain-text files.

```mermaid
flowchart LR
    C[Telnet client] --> S[mudd server]
    S --> Wd[(Tenant world<br/>KDL rooms · regions · palette)]
```

See [Architecture → Overview](architecture/index.md) for the full component
breakdown.

## What works today

- `mudd` accepts telnet connections and serves one or more tenants, each
  with its own database and in-memory world.
- Players get a built-in command set: login and registration, character
  selection, and movement and interaction in the world. See [Playing →
  Commands](playing/commands.md).
- Builders write rooms, exits, and regions as plain KDL files. Loading is
  strict and reports specific errors. See [Building →
  World files](building/world-files.md).
- Room text can carry `{tag}…{/}` markup, resolved against the tenant's
  color palette when the world loads. Players see it as 16-color ANSI; see
  [Architecture → Rendering](architecture/rendering.md) for how it is
  delivered.
- Tenants share no state. Each one has its own database, in-memory world,
  and listener.
- All player-facing text the engine emits goes through one translatable
  message-key layer, which currently holds English only. See [Architecture →
  Internationalization](architecture/i18n.md).

## Where to go next

- [Playing](playing/getting-started.md): connect, log in, and play.
- [Building](building/world-files.md): write a tenant's world in KDL.
- [Operating](operating/running-a-server.md): run and configure a `mudd`
  server.
- [Architecture](architecture/index.md): how the running server fits
  together.
