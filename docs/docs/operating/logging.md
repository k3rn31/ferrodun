# Logging

`mudd` writes structured logs to stdout via `tracing`. Two settings control
the stream:

| Setting | Values | Default | Effect |
|---|---|---|---|
| `RUST_LOG` (env) | any `tracing` filter (`info`, `debug`, `mud_db=debug`, …) | `info` | Log level filter |
| log format (`--log-format` / `MUDD_LOG_FORMAT` / `log_format`) | `text`, `json` | `text` | Human-readable text or JSON for log aggregators |

`RUST_LOG` is the standard `tracing` filter, read directly from the
environment. The log format is a server-wide configuration value like
`rate` and `burst`, so it follows the same precedence, lowest to highest:
built-in default, `log_format` in `config.toml`, the `MUDD_LOG_FORMAT`
environment variable, then the `--log-format` command-line flag. For example,
`--log-format json` or `MUDD_LOG_FORMAT=json` switches the stream to
line-delimited JSON for a log aggregator.

What the levels mean:

- `error`: the operator must act. Examples are a database or IPC failure, or
  a fatal tenant task exit.
- `warn`: world content is broken, and the server worked around it. Examples
  are a missing i18n key, a bad markup tag, or an unknown style role. Fix the
  content.
- `info`: boot and shutdown only. A healthy server logs a few lines per
  tenant at startup and then nothing at this level.
- `debug`: per-session diagnostics such as connections, logins, command
  dispatch, and IPC handshakes.
- `trace`: everything that happens on each tick.

Every line is tagged with the owning `tenant` and, where applicable,
`session_id`, so you can filter one tenant's traffic out of a multi-tenant
process.
