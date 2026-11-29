# Ferrodun — Journal

Breadcrumb trail of implementation work. Newest entries at the bottom. Code is
the source of truth when this log drifts. Entries through M1 are compacted to
one line each; full-format entries (per `CLAUDE.md`) resume for new work below
the `--- current work ---` marker.

## Phase 0 — foundations (2026-06-25)

- **Roadmap** — authored `PLAN.md` (Phase 0 + M1–M8 decomposition); set the
  `SPEC`/`PLAN`/`JOURNAL` roles in `CLAUDE.md`.
- **P0-01** — virtual Cargo workspace (`resolver = "3"`, root lints); `main`
  moved to `crates/mudd`; CI runs fmt/clippy/test.
- **P0-02** — versioned MkDocs + Material docs site under `docs/` (uv project,
  `mike`); `docs.yml` builds strict on PRs, deploys `next` on `main`, snapshots
  on tags.

## M1 — Walk and talk (2026-06-25 → 2026-07-16)

Core runtime (`mud-core`):
- **M1-01** — `EntityId`/`TenantTag` newtypes; 8-byte 12/32/20-bit layout;
  burn-on-generation-wraparound encoded in the type.
- **M1-02** — per-tenant generational arena (hand-rolled); alloc/free/resolve;
  cross-tenant resolution rejected (`CrossTenant` ≠ `StaleHandle`).
- **EntityKey/EntityId split** — durable persistence identity vs ephemeral
  in-memory handle.
- **M1-03** — `EntityKey` (durable entity identity) + core domain newtypes.
- **M1-04** — `Place` enum (Room only) + spatial surface.
- **M1-05** — hot side-tables (`LocationOf`/`Inventory`) + `Place::occupants`.
- **M1-06** — 20 Hz scheduler tick + `MutationCommand` (M1 subset).
- **M1-07** — locks DSL (chumsky parse → resolve → eval).
- **housekeeping** — mud-core reorg, comment cleanup, integration tests.

Persistence (`mud-db`):
- **M1-08** — SQLx + per-tenant SQLite backend.
- **M1-09** — write-through + boot load (arena-as-cache keyed by `EntityKey`).
- **review & polish** — mud-db crate review.

Wire/IPC + Gateway/World split (`mud-schema`, `mud-ipc`):
- **M1-10** — `mud-schema` directional postcard IPC frames.
- **M1-11a** — `mud-schema` resume-handshake vocabulary.
- **M1-11b** — `mud-ipc` transport + resume handshake + single-process mode.
- **checkpoint** — unify the write-model dispatch.
- **checkpoint** — error boundaries & visibility audit + fixes.

World loading (`mud-world`):
- **M1-12** — KDL room loader + tenant config; **unit test coverage** follow-up.
- **M1-12a** — `RegionKey` (region spec gap closed).
- **M1-12b** — region manifest loader + room binding.
- **M1-12c** — regions mandatory (dropped the implicit default).

Styled output + i18n (`mud-core`, `mud-net`, `mud-i18n`):
- **M1-13a** — styled-text model + palette + builder markup.
- **M1-13b** — per-session ANSI renderer (`mud-net`).
- **M1-13** — review fixes + SPEC §3.20.2.4.
- **M1-14** — engine-string lookup seam (`mud-i18n`).

Command pipeline (`mud-cmd`, `mud-engine`):
- **M1-15** — `mud-cmd` CmdSet merge + trie parser (+ review fixes: alias
  ownership, empty-token parse).
- **M1-16** — command pipeline in World (new `mud-engine` crate).
- **M1-17** — built-in command substrate (PR-A), handlers (PR-B),
  review fixes, movement-to-nowhere follow-up.

Accounts + sessions (`mud-account`, `mud-session`):
- **M1-18** — accounts + login (argon2id; `mud-account` + `mud-db` repository).
- **M1-19** — session FSM (login states); **M1-19a** session-dependent
  built-ins (`who`, `quit`, broadcast).
- **i18n rework** — per-world locale; dropped `CallerContext.locale`.

Networking + runtime (`mud-net`, `mud-gateway`, `mudd`):
- **M1-20** — `mud-net` telnet core.
- **M1-21** — `mud-gateway` library.
- **M1-22** — `mudd` single-process multi-tenant wiring.
- **M1-24** — tenant catalogue + `mudd serve`/`tenant` subcommand CLI
  (+ `command.*` pipeline en templates).
- **M1-25** — password echo suppression.
- **M1-26** — ANSI renderer wiring (+ emote/tell palette-role fix).
- **M1-27** — room presence (spawn/leave announcements, players in look).
- **M1-28** — telnet line discipline (block termination + prompt framing).

Cross-cutting (2026-07-07 → 07-11):
- **crate-audit hardening** — 12 SDD plans applied across crates.
- **#37** — consolidated the Direction↔word contract.
- **clippy suppressions** — audited and eliminated.
- **logging L0–L5** — subscriber config; tenant/session spans + level
  reclassification; i18n missing-key inheritance; mud-db lifecycle; ipc/gateway
  connection lifecycle; session auth-outcome events (+ L0 follow-up, review
  cleanup).
- **config** — removed tenant `FERRODUN_` env overrides.
- **docs** — consistency sweep, nav reorder, strict build.

## --- current work ---

## 2026-07-17 — mud-db crate-internal error conversions (#19)

- **Spec:** §1.7 (no third-party errors across public APIs); design doc 2026-07-17-mud-db-internal-error-conversions-design.md
- **Done:** removed public `From<sqlx::Error>`, `From<sqlx::migrate::MigrateError>`, `From<tokio::task::JoinError>` from `DbError`; added `pub(crate)` `from_sqlx`/`from_migrate`/`from_join`; rerouted 27 propagation sites in sqlite/{mod,accounts,persistent_world}.rs. Pure refactor, no behavior change. `JoinError` impl included beyond the issue text (same defect). TenantConfig Deserialize finding split off as #73.
- **Verify:** `cargo test --workspace`, clippy `-D warnings`, `cargo fmt --all --check`, DoD greps for `impl From<sqlx|tokio`.
- **Next:** #73 (mud-world TenantConfig raw-deserialization bypass).

## 2026-07-17 — Unambiguous play resolution (#32)

- **Spec:** §3.15.1.4 — names MUST NOT be all digits; play MUST accept name (case-insensitive) or displayed 1-based ordinal (amended this PR)
- **Done:** `NameError::AllDigits` on the shared name rule; `SessionMessage::NoSuchPuppet` for a failed play; numbered multi-line character menu; SPEC + player docs updated
- **Verify:** `cargo test --workspace`, `cargo clippy --workspace --all-targets`, `uv run mkdocs build --strict`
- **Next:** none

## 2026-07-17 — Single resolve_puppet per successful Enter (#33)

- **Spec:** docs/superpowers/specs/2026-07-17-single-resolve-puppet-design.md — carry the resolved EntityId through the FSM instead of re-resolving at bind
- **Done:** `EffectResult::Entered { entity }`; `Terminal::Bound` carries `entity: EntityId` (replacing `puppet: EntityKey`); engine `apply_terminal` binds directly, now sync, second resolve and its impossible-failure arm deleted
- **Verify:** `cargo test --workspace`; new pin `a_successful_enter_resolves_the_puppet_exactly_once` (counting fake backend); `cargo clippy --workspace --all-targets` clean
- **Next:** none — no observable behavior change, no docs-site impact

## 2026-11-29 — Gateway survives accept() errors (#77)

- **Spec:** §2.1.1 — connection failures are per-connection, not gateway-wide; docs/superpowers/specs/2026-11-29-gateway-accept-resilience-design.md
- **Done:** accept errors logged (client-induced aborted/reset/refused at debug, others at error + 100 ms backoff) and never end `serve`; crate-internal `Listener` seam (`serve` → `serve_on`); removed `GatewayError::Accept`
- **Verify:** `cargo test --workspace`; new scripted-listener tests `transient_accept_error_keeps_serving`, `client_induced_accept_error_keeps_serving` (RED: gateway closed the channel); clippy clean
- **Next:** connection cap / pre-login timeout (fd-exhaustion root cause) — propose issue

## 2026-11-29 — Humanize docs prose

- **Spec:** n/a (docs only)
- **Done:** Rewrote prose in all 16 pages under `docs/docs/` to drop AI-style tells (em dashes, decorative bold, "seam"/"simply" phrasing, self-describing intros). Code blocks, tables, links, Mermaid unchanged. Fixed two stale claims: `index.md` said players don't see color (they do, ansi16); `architecture/sessions.md` said echo is never suppressed (gateway sends `WILL ECHO` during password capture, `crates/mud-gateway/src/connection.rs:173`).
- **Verify:** `uv run mkdocs build --strict` passes; grep shows no em dashes outside table placeholders.
- **Also:** README rewritten the same way; fixed its stale "plain text to players" claim and its quickstart (`mudd --tenant-dir` → `mudd serve --tenant-dir`, flag lives on `ServeArgs`). Added CLAUDE.md "Prose and world text" rule: run `humanizer:humanizer` on all user-facing text and world content.
- **Next:** none.

## 2026-11-29 — Login rate limit + non-blocking login effects (#78)

- **Spec:** §3.15.1.2 — login attempts limited per source (5/min, leaky bucket), stricter than and separate from §2.1.1; SPEC reworded from "at Gateway" to "per source, before credential verification" (gateway-side counting was bypassable by pipelining). Design: docs/superpowers/specs/2026-11-29-login-rate-limit-async-effects-design.md
- **Done:** `PeerAddr` (redacted Debug) on `SessionConnect`, schema v4; `RateLimiter::draining` + `RefillPeriod`; per-source `LoginLimiter` (IPv6 /64, IPv4-mapped folded, drained buckets pruned); `EffectResult::RateLimited` → `TooManyAttempts`; `SessionService::on_input`/`on_effect` are sync and hand out `PendingEffect`s; World loop runs them in a `JoinSet` (panic = fail-stop); process-wide `MAX_CONCURRENT_CREDENTIAL_CHECKS = 4` semaphore in `DbBackend`. Docs: Playing getting-started, Architecture sessions.
- **Verify:** `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `uv run mkdocs build --strict`; end-to-end `pipelined_login_attempts_are_rate_limited` (fails with the limiter disabled).
- **Review fix:** input sent while a login effect is in flight is held per session (cap 8) and replayed in order after the result, so autologin bursts survive (`typed_ahead_login_lines_are_replayed_after_each_effect`).
- **Next:** the resume handshake must carry `PeerAddr` once resume with live sessions is wired; no operator knob for the login rate yet.
