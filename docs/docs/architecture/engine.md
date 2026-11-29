# Engine & the tick loop

This page explains how a tenant's world advances over time, and how one
player input line becomes a reply and, a tick later, a world change.

## The fixed-tick scheduler

Each tenant's world advances on a fixed cadence: `TICK_HZ = 20`
(`TICK_PERIOD = 50ms`). Both are constants in `mud-core`'s `Scheduler` and
cannot be configured per tenant. The `Scheduler` is deterministic and has no
clock of its own: it holds a FIFO queue of `MutationCommand`s and a tick
counter. The wall-clock driver lives in `mudd` (`world_loop.rs`), which runs
a `tokio::time::interval(TICK_PERIOD)` and calls `Scheduler::tick` on every
tick.

A `MutationCommand` pairs a primitive `Effect` with an optional
`Precondition`. On each tick, `Scheduler::tick` drains the whole queue in
arrival order and checks each command's precondition against the current
`World` at apply time. If the precondition fails, the effect is skipped and
a `PreconditionFailed` event is emitted, so no partial effect is ever
applied. The drain is single-threaded and strictly sequential, which gives
per-entity serialization and last-writer-wins with no extra machinery: two
commands touching the same entity apply in submission order, and the second
overwrites the first.

## The command pipeline

A player input line runs through an ordered pipeline
(`mud-engine`'s `Pipeline::dispatch`):

1. **Resolve** the session to its caller (account, puppet, location).
2. **Merge** the caller's command layers into one lookup table.
3. **Parse** the line against that table (`mud-cmd`: tokenizing and
   prefix-matching against registered command names).
4. **Lock-check** the caller against the matched command's lock, if any.
5. **Dispatch** to the bound handler (`mud-engine::builtins`), which runs
   against a read-only snapshot of the world and returns a reply plus zero
   or more `Effect`s.
6. **Render** the reply immediately, in the same run, and emit it to the
   caller's session (and to any broadcast audience).

The handler's `Effect`s are not applied inline. The pipeline hands them
back to its caller (`mudd`'s world loop), which submits them to the
`Scheduler`, and they are applied to the world on the next tick. A command's
rendered reply can therefore arrive up to one tick before its world
mutation: the pipeline runs once per input line, the scheduler runs once per
tick, and each is driven independently.

The render step passes styled output through without flattening it, and the
gateway renders it to ANSI per session (see [Rendering &
color](rendering.md)).

```mermaid
flowchart TD
    In[Player line] --> P["Parse & prefix-match<br/>mud-cmd"]
    P --> D["Dispatch to handler<br/>mud-engine"]
    D --> H["Handler runs<br/>builtins"]
    H --> R[Render reply]
    R --> Out[Emit to session]
    H --> Eff[Effects]
    Eff --> A["Apply to world on next tick<br/>mud-core scheduler"]
```

## See also

- [Architecture overview](index.md)
