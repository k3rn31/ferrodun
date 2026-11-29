# World files

A Ferrodun game lives in a tenant folder: a directory holding the tenant's
configuration, its rooms, and its welcome banner. Builders write all of it as
plain text, using [KDL](https://kdl.dev) for structure and a small TOML
config.

```
my-game/
  config.toml        # tenant configuration
  welcome.kdl        # the pre-login welcome banner
  world/             # rooms, scanned recursively
    town/
      region.kdl     # declares the region the town's rooms belong to
      town.kdl
    keep/
      region.kdl     # declares the region the keep's rooms belong to
      cellar.kdl
```

Rooms and regions each have their own page:

- [Rooms](rooms.md) are the places players move through, written as
  `world/*.kdl`.
- [Regions](regions.md) are the named groups every room belongs to, each
  declared by a `region.kdl`. Every room lives inside a region folder; room
  files cannot sit directly at the root of `world/`.

## Tenant configuration (`config.toml`)

```toml
start_room = "town_square"  # required: the slug of the room new players start in
banner     = "welcome.kdl"  # optional: banner file, relative to the tenant folder
```

The `config.toml` in a tenant's folder is that tenant's entire
configuration. No environment variable overrides tenant settings, so nothing
outside the folder can change one tenant, or every tenant in a multi-tenant
server at once.

## Welcome banner (`welcome.kdl`)

The banner is shown to a connection before login. It is a single KDL node with one
string:

```kdl
banner "Welcome to Ferrodun.\nType `register` or `login`; `help` for commands."
```

## Errors

Loading is strict. A mistake stops the load with an error that names the
file or field at fault.

For rooms, the load stops on a malformed KDL file, a duplicate slug, an exit
to an unknown room, an unknown direction, an invalid slug, a room without a
description, an unrecognized node or field (such as a misspelled
`descriptipn`), a `banner` path that points outside the tenant folder, or a
`start_room` that names no room.

For regions, the load stops on a room that no `region.kdl` covers, a
`region.kdl` at the `world/` root, a duplicate region slug, a nested
`region.kdl`, or a manifest that does not declare exactly one region.
