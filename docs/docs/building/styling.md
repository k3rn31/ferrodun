# Color & styling (`palette.kdl`)

Builders never write raw terminal escape codes. You write a semantic role or
a named color, and the engine compiles it to whatever each player's client
can display. This page covers the two things a builder controls: the
palette, and the markup you put in room fields.

## The palette

A palette maps semantic roles (like `error` or `say`) and named colors (like
`cyan`) to concrete 24-bit colors and attributes. The engine ships a built-in
baseline palette, so you do not need a palette file at all. To restyle the
game, put a `palette.kdl` in your tenant folder; everything you declare there
is layered on top of the baseline.

```kdl
// palette.kdl

// Named colors: reusable, referenced by builder markup and roles.
color "flame" "#ff7733"
color "moss"  "#5f8b4c"

// Roles: the engine's own output categories. Override a baseline role to
// restyle every message that uses it, without touching any content.
role "error"  fg="#ff5555"
role "alert"  fg="#ffffff" bg="#aa0000" bold=#true
role "say"    fg="moss"
```

- Colors are written as `#rrggbb` (24-bit). Markup (`{fg=flame}`) and roles
  can both refer to a named color.
- Roles take `fg=…` / `bg=…` (a `#rrggbb` literal or the name of a color)
  and the attribute flags `bold` / `italic` / `underline` / `blink` /
  `reverse`, written with KDL 2.0 keyword booleans: `bold=#true`.
- Anything you declare overrides or extends the baseline. Anything you leave
  out keeps its baseline value.

The baseline defines at least the roles `error`, `system`, `alert`,
`prompt`, `say`, `emote`, and `tell`, plus the sixteen standard named colors
(`black`, `red`, …, `bright_white`). Overriding a role restyles all of the
engine's output in that category. For example, to repaint every `say` line,
override the `say` role; you don't edit any command.

## Styling room fields

Room `title` and `description` fields accept a compact markup. The engine
decides which markup each field allows:

| Field         | Default       | Inline markup allowed                          |
|---------------|---------------|------------------------------------------------|
| `title`       | bold          | none; the title is always bold                 |
| `description` | none          | palette colors + `bold` / `italic` / `underline` |

```kdl
room "shrine" {
    title "Sunken Shrine"
    description "Water laps at a {fg=flame}glowing rune{/}. The air is {b}cold{/}."
}
```

The markup tags:

- `{fg=<name>}` … `{/}`: foreground color. `<name>` must be a palette color
  name. Field markup does not accept raw `#hex`, so every color comes from
  the palette and can be restyled there.
- `{bg=<name>}` … `{/}`: background color.
- `{b}` / `{i}` / `{u}` … `{/}`: bold / italic / underline.
- `{/}` closes the nearest open tag. Tags may nest.
- Write a literal brace as `{{` or `}}`.

If you use a tag a field does not allow, or name a color the palette does
not define, the world still loads. The engine keeps your text, drops the
unknown styling, and logs a warning so you can find the typo. Malformed
markup (an unterminated tag) is also kept as literal text with a warning.

!!! note "Builder text is trusted"

    Markup in builder-authored files is compiled normally. Markup typed by
    players goes through a separate path that escapes it by default, so
    players cannot inject styling into other players' output.

!!! note "Color renders at 16-color ANSI for now"

    The engine parses, validates, and compiles palette roles, named colors,
    and markup, and the live output path renders them. Every session's
    output is sent as ANSI escape sequences, so players see color and
    attributes at the tenant's default tier.

    The engine can deliver color at four tiers (mono, ansi16, xterm256,
    truecolor) and downsamples the truecolor you write deterministically.
    Every session currently renders at the fixed tenant default tier
    (`ansi16`), because per-client tier negotiation (detecting 256-color and
    truecolor clients) is not implemented yet. See [Rendering &
    color](../architecture/rendering.md) for the mechanism and for which
    parts are connected.
