# Regions (`region.kdl`)

A region is a named group of places, such as a town, a keep, or a stretch of
wilderness. Every room belongs to exactly one region, and regions are
mandatory. To declare one, put a `region.kdl` file at the root of a
subfolder of `world/`. Every room anywhere under that subfolder belongs to
it.

```kdl
// world/keep/region.kdl
region "old_keep" {
    name "The Old Keep"   // optional display name
}
```

With this file in place, `world/keep/cellar.kdl` and any other [room](rooms.md)
under `world/keep/` belong to the `old_keep` region. A game with only one
region still needs a region folder; put your rooms under it (`world/town/`,
etc.).

The rules:

- Every room must live in a region. The loader rejects a room that no
  `region.kdl` covers; there is no implicit fallback region. This means you
  cannot put room files directly at the root of `world/`.
- A region is named by the slug inside its `region.kdl` (`old_keep`), never
  by its folder. You can rename or move the folder without changing the
  region.
- All the rooms under a region's folder share that region. Regions cannot
  nest: a `region.kdl` inside another region's folder is rejected.
- Two regions cannot share a slug.
- A `region.kdl` placed directly at the root of `world/` is rejected. That
  slot is reserved for future world-wide region defaults.

!!! note "Who may edit a region"

    Ferrodun does not manage builder permissions. Each region is a
    self-contained folder, so whoever can write to that directory can edit
    the region. Control it with your filesystem or version control (for
    example, a `CODEOWNERS` entry per region folder).
