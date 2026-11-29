# Ferrodun

Ferrodun is a pure-Rust MUD/MU\* engine. A `mudd` process serves one or
more tenants over telnet. Each tenant is an isolated stack with its own
database and its own hand-authored world, loaded from plain-text files.

## What works today

- `mudd` accepts telnet connections and serves one or more tenants, each
  with its own database and in-memory world.
- Players get a built-in command set: login and registration, puppet
  selection, and movement and interaction in the world.
- Builders write rooms, exits, regions, and a color palette as plain KDL
  files. Loading is strict and reports specific errors. Room text can carry
  markup resolved against the palette when the world loads, and players see
  it as 16-color ANSI.
- Tenants share no state. Each one has its own database, in-memory world,
  and listener.
- All player-facing text the engine emits goes through one translatable
  message-key layer, which currently holds English only.

## Vision

Ferrodun aims to become a type-driven engine where illegal states are
unrepresentable, with worlds that non-programmers can script through
plain-text formats, multi-tenancy built in from the start, and support for
many more clients than raw telnet. For the full roadmap, see
[`SPEC.md`](SPEC.md) (the specification) and [`PLAN.md`](PLAN.md) (the
phased implementation plan).

## Quickstart

```
mudd serve --tenant-dir /path/to/tenant
```

This serves a tenant directory over telnet on `127.0.0.1:4000`. For the full
walkthrough, see the [docs site](https://k3rn31.github.io/ferrodun/).

## Documentation

The documentation for players, builders, and operators is published at
[k3rn31.github.io/ferrodun](https://k3rn31.github.io/ferrodun/). To build and
serve it locally:

```
cd docs && uv run mkdocs serve
```

## License

Ferrodun is licensed under the [BSD 3-Clause License](LICENSE).
