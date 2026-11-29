# Localization

Ferrodun renders every engine message through a translation layer, so a
tenant can declare which language its messages should render in. Only
English (`en`) ships today, and there is no supported way to add another
language yet.

## The `locale` key

A tenant's `config.toml` may set the rendering locale:

```toml
locale = "en" # optional; default "en"
```

The engine uses this value for every line it emits. See
[Configuration](../operating/configuration.md) for the tenant's other
settings.

## What happens with a non-English locale

Message lookup tries, in order: the requested `(locale, key)`, then
`(en, key)`, then the literal key text. Only `en` message templates exist,
so setting `locale = "fr"` (or any other value besides `en`) renders English
text through the fallback, with no warning, because an `en` hit counts as a
hit. The server logs a one-time warning only for a key that is missing from
every catalog, `en` included, and none of the built-in commands use such a
key today. Players see English.

See [Architecture → Internationalization](../architecture/i18n.md) for the
`t!(locale, key, args)` macro and the resolution order in detail.
