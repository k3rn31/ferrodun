# Rendering & color

This page explains how styled text is written and compiled, and how it
reaches a player's terminal.

## Authoring and compilation

Builders never write terminal escape codes. Room `title` and `description`
fields accept a compact `{tag}…{/}` markup (see [Color &
styling](../building/styling.md)). At world load, `mud-core`'s markup
compiler (`mud-core/src/text/markup.rs`) parses that markup and resolves any
named color or role against the tenant's `Palette`. The result is flat
`StyledText`: a sequence of spans, each carrying its own resolved style.
Malformed or unknown tags never abort loading; the compiler keeps the inner
text and records a diagnostic.

The command pipeline works the same way at runtime. A handler builds its
reply as `StyledText` and tags spans with semantic roles (`error`, `say`,
`emote`, …) instead of concrete colors, so a palette override restyles a
whole category of output without any change to handler code.

## Delivery to the terminal

`mud-net` has a unit-tested renderer that turns `StyledText` into ANSI
escapes for a session's color tier, and it is connected to the live output
path:

- `crates/mud-net/src/tier.rs` defines `Tier` (`Mono` / `Ansi16` /
  `Xterm256` / `Truecolor`) and `resolve_tier`, which forces `Mono` when
  `NO_COLOR` is set and otherwise falls back to the tenant default
  (`DEFAULT_TENANT_TIER = Tier::Ansi16`). No client signal sets the
  `NO_COLOR` input yet, so every live session currently passes `false`.
- `crates/mud-net/src/convert.rs` downsamples a resolved `Style` to the
  target tier's representation.
- `render()` in `crates/mud-net/src/render.rs` walks a `StyledText`'s
  spans, resolves each span's role against the session's `Palette`, and
  writes the escape sequence for the tier around each span's text. Under
  `Mono` only color is dropped; bold, italic, and underline are kept.

On the engine side, `Pipeline::dispatch` in
`crates/mud-engine/src/pipeline.rs` passes every reply and broadcast through
as `StyledText`, without flattening it. It crosses the IPC boundary inside
`WorldFrame::Output` (`OutputText` wraps `StyledText`). The gateway's
per-connection task is the only place that generates escape sequences: it
renders the text with `mud_net::render` against the tenant's `Palette`
before telnet encoding. Every session currently renders at the tenant
default tier (`ansi16`). Per-session tier negotiation (TTYPE, terminal
identification) is not implemented yet, so `resolve_tier` runs with no
client signal. ANSI escapes also survive the legacy-charset path: for
non-UTF-8 clients, the ASCII transliteration skips escape sequences and
transliterates only the text between them.

## Line discipline

The gateway decides how each block of output is written to the socket.
Every output block is preceded by a blank line. A completed message block
ends with CRLF, while a prompt block (`Password:`) is left unterminated so
the cursor rests on the prompt line. Every block is followed by one EOR/GA
prompt frame. The treatment a block gets travels over the wire as
`OutputKind` (`Line` / `Prompt`) on `SessionOutput` in `mud-schema`. The
engine sets it where the output is produced (only the password and confirm
prompts are prompts) and joins the output of one input line into a single
block.

```mermaid
flowchart TD
    M["Builder markup<br/>+ palette roles"] --> C["Compile at world load<br/>mud-core::text::markup"]
    C --> ST[StyledText]
    ST --> P["Pipeline::dispatch<br/>mud-engine/src/pipeline.rs"]
    P --> F["WorldFrame::Output<br/>styled text over IPC"]
    F --> R["Gateway connection<br/>mud_net::render · palette · tier"]
    R --> A["ANSI-escaped text<br/>to telnet client"]
```

## See also

- [Architecture overview](index.md)
- [Engine & the tick loop](engine.md): where the render step sits in the
  command pipeline.
- [Color & styling](../building/styling.md): the palette and markup syntax
  for builders.
