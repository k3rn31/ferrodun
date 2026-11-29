# Rooms (`world/*.kdl`)

Every room lives under `world/`. The loader scans the folder recursively, so
you can split rooms across as many files and subfolders as you like. Each
room must sit inside a [region folder](regions.md); room files cannot sit
directly at the root of `world/`.

```kdl
room "town_square" {
    title "Town Square"
    description "A bustling cobbled square ringed by shuttered stalls."
    exit "north" "market"
    exit "down" "cellar"
}
```

Each `room` node takes:

| Field | Required | Meaning |
|---|---|---|
| slug (the node argument, e.g. `"town_square"`) | yes | The room's durable name. Other rooms, exits, and `start_room` refer to it. Must be a slug: lowercase letters, digits, `_`, and `-`. |
| `title` | no | A short display name, distinct from the description. |
| `description` | yes | The text a player sees when looking at the room. |
| `exit "<direction>" "<slug>"` | any number | A way out, leading to another room's slug. Directions: `north`, `east`, `south`, `west`, `up`, `down`. |

Exits may point to rooms defined in any file. The loader resolves slugs
across the whole `world/` folder after it has read every file.

## Naming rooms

A room's slug is its permanent name. Choose something short and descriptive
(`town_square`, `keep_cellar`) and don't change it once your game is live.
Players' saved locations are stored by slug, so renaming a slug moves the
room out from under anyone standing in it. When that happens, the game
refuses to start instead of silently relocating those players.

The `title` is only the display name. You can change it at any time without
affecting saved locations.

!!! tip "Pick a naming convention early"

    All slugs in a game share one flat namespace. Once you have hundreds of
    rooms, a consistent pattern keeps them unique and easy to scan. A common
    choice is `<region>_<room>`, which prefixes every slug with its region:

    ```kdl
    room "harbor_docks"     { description "..." }
    room "harbor_warehouse" { description "..." }
    room "keep_gate"        { description "..." }
    room "keep_cellar"      { description "..." }
    ```

    With this pattern a region's rooms sort together, exits are easy to read
    (`exit "north" "keep_gate"`), and the slugs can match your folder layout
    (`world/harbor/`, `world/keep/`). Whatever scheme you pick, use it
    everywhere.
