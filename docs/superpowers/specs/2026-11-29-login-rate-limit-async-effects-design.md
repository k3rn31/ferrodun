# Login rate limit + non-blocking login effects (#78) — design

## Intent

Issue #78 (P0, M1 / 0.1.0). Login attempts are unthrottled beyond the 10 lines/s
command limit, and every argon2 check is awaited inline by the tenant's World
loop (`crates/mudd/src/world_loop.rs:133` → `SessionService::on_input` →
`drive` → `perform`, `crates/mud-engine/src/session/mod.rs:184-310`). One
unauthenticated client can therefore brute-force passwords *and* freeze ticks
and every other session's input. Both halves are fixed in this one change, at
the user's request.

## Goals / non-goals / anti-goals

- **Goal 1:** at most 5 credential checks (login or registration) per source
  per minute, leaky bucket, independent of and stricter than the §2.1.1
  command limit. A refused attempt never reaches the backend.
- **Goal 2:** no login-path backend I/O (argon2, DB, puppet hydration) is
  awaited by the World loop; ticks and other sessions continue while it runs.
- **Goal 3:** bounded resource use under attack: limiter memory, concurrent
  argon2 hashes.
- **Non-goals:** the structured `rate_limited` client event (GMCP, M3); an
  operator config knob for the login rate (the default is fixed until someone
  needs it); one-session-per-account (§3.15.1.6, not yet implemented, unchanged
  here); making in-world command dispatch async.
- **Anti-goals:** a limiter a scripted client can bypass; peer IPs appearing in
  logs; an honest player locked out by normal typing (usernames, menu choices
  must not count).

## Approaches considered

### Where the login limiter lives

1. **Gateway, counting lines received while echo is suppressed.** Rejected:
   bypassable. A client pipelines `connect alice\npassword\n` in one packet; the
   gateway forwards both lines before the World's `Echo(Suppressed)` frame
   arrives, so the password line is uncounted yet still triggers argon2.
2. **Gateway decides, World asks per attempt** (new request/verdict frame pair,
   World waits for the verdict). Keeps SPEC's "at Gateway" literal, but adds a
   round-trip, a waiting state per login, and a hung-verdict failure mode.
3. **World decides, keyed by a source address the gateway passes on connect
   (picked).** The check sits exactly where an Authenticate/Register effect is
   about to run, so it counts precisely one attempt per credential check and
   cannot be bypassed by pipelining. Shares the code path with Goal 2. Tradeoff:
   buckets reset on a World restart, and SPEC §3.15.1.2 wording must change (see
   *SPEC change*). Picked by Claude on the user's instruction "most secure and
   architecturally sound".

### How login I/O leaves the World loop

1. **Effects become values the loop spawns; results come back as events
   (picked by the user).** The FSM already has `Awaiting*` states that drop
   input while an effect is in flight (`crates/mud-session/src/fsm.rs:185-193`).
2. One task per logging-in session. Rejected: every task would need mutable
   access to the shared session map.
3. Offload only argon2. Rejected: DB and hydration awaits still stall the loop.

## SPEC change (needs user approval with this doc)

§3.15.1.2, replace "Login attempts MUST be rate-limited at Gateway (default: 5
attempts per source per minute, leaky-bucket)" with:

> Login attempts MUST be rate-limited per source before credential
> verification (default: 5 attempts per source per minute, leaky-bucket). The
> source address is captured by the Gateway and carried to the World with the
> session; the check MUST happen where the attempt is recognized, so pipelined
> input cannot bypass it.

The rest of the sentence ("independent of and stricter than the §2.1.1 command
rate limit") stays. The builder makes this SPEC edit in the same change, once
this doc is approved.

## Design

### Source address

- New newtype in `mud-schema`: `PeerAddr(IpAddr)`, serde-encodable, **no
  `Display`**, and a `Debug` that redacts the address (PII; logging strategy §6).
- `SessionConnect` gains `source: PeerAddr`. The gateway fills it from the
  accepted socket's `addr.ip()` (`crates/mud-gateway/src/lib.rs:96`).
- `ResumeHandshake` is not changed: resume with live sessions is not wired yet
  (`world_loop.rs` requires `live.is_empty()`). When it is, it must carry
  sources too. Noted as a follow-up in the journal.

### Per-source limiter

- `mud-net::RateLimiter` today takes a per-second integer rate, which cannot
  express 5/minute. Generalize its construction so a bucket is "capacity N,
  drains N per period P" (e.g. a constructor taking `Burst` plus a typed
  period). The existing command-limit constructor and tests keep working.
  Exact type shape is the builder's call; no raw primitives on the public API.
- New `LoginLimiter` (in `mud-engine`, beside the session driver; `mud-engine`
  takes a `mud-net` dependency if it lacks one): a map from a **source key** to
  `RateLimiter`, default 5 attempts / 60 s.
  - Scope: one `LoginLimiter` per tenant (per `SessionService`). *Claude's
    call:* accounts are tenant-scoped (§3.15.1.1) and each tenant has its own
    gateway, so a per-tenant budget matches "per source" at the Gateway.
  - Source key: an IPv4 address as is (an IPv4-mapped IPv6 address is first
    converted to plain IPv4, or every IPv4 client on a dual-stack listener
    would share one /64 bucket); any other IPv6 address masked to its **/64**.
    *Claude's call:* one host usually owns a whole /64, so keying on the full
    address would let one attacker rotate addresses for unlimited buckets.
  - Memory: entries whose bucket has fully drained are pruned (amortized during
    `check`, or on a cheap periodic sweep; the builder decides). The map then
    holds only sources with an attempt in the last minute. *Claude's call:* no
    hard cap on the map. Every entry needs a live TCP connection that reached
    a password prompt, so the map grows with connection rate, not with any
    unauthenticated input. Connection caps are a separate concern (see #77's
    non-goals), and a cap with eviction or global refusal would risk locking
    out honest players.
  - Time is injected (`now: Instant`), matching `RateLimiter`.
- `SessionService::connect(session, source)` records the source per session.
  Each time the driver is about to hand out `Effect::Authenticate` or
  `Effect::Register`, it calls `limiter.check(source, now)`:
  - `Forward`: the effect goes out (see below).
  - `Drop`: the effect is never performed; the driver immediately feeds the
    FSM a new `EffectResult::RateLimited`. The FSM goes back to `Anon` (echo
    re-enabled by the existing `echo_change` logic) and shows a new
    `SessionMessage::TooManyAttempts` ("Too many login attempts. Try again
    later."). It gets a new i18n key in the shipped catalogs. The message says
    nothing about whether the account exists.
- `CreatePuppet` and `Enter` are not counted (no credential check).
- A registration costs one attempt (one `Register` effect), not two.

### Effects as spawned work

- `SessionService::on_input` stops awaiting the backend. `Routing::Login` gains
  `pending: Option<PendingEffect>`: an opaque value holding `(SessionId,
  Effect)`. It is produced only after the limiter allowed it.
- `PendingEffect::run(self, backend) -> (SessionId, EffectResult)` is today's
  `perform` moved to a free function that needs only the backend.
- New `SessionService::on_effect(session, result, now) -> Routing` continues
  the old `drive` loop from that result (render messages, apply terminal, or
  produce the next `pending`). A result for a session that no longer exists
  (disconnected mid-flight) is dropped with a `debug` event. A committed
  registration stays committed, which is fine.
- World loop (`crates/mudd/src/world_loop.rs`): a `JoinSet<(SessionId,
  EffectResult)>`; each `pending` is spawned with a clone of the backend. A new
  `select!` arm handles `join_next()` (guarded so an empty set doesn't busy-loop)
  and routes the result through `on_effect`, sending outputs/echo/close and the
  presence announcement exactly as the `Routing::Login` branch does now. That
  branch is shared, not duplicated.
  - A `JoinError` (backend panic) is fatal: `run` returns `Err` and the process
    fails stop (design §8, same as a tick DB error). *Claude's call:* a
    panicking backend is a bug, and silently stranding the session in an
    `Awaiting*` state would hide it.
  - When the loop ends, dropping the `JoinSet` aborts in-flight effects. A
    register aborted mid-transaction rolls back via sqlx.
- All four effects (`Authenticate`, `Register`, `CreatePuppet`, `Enter`) take
  the spawned path; only the first two are rate-limited. *Claude's call:* one
  path keeps the driver simple, and `CreatePuppet` does DB I/O that must not
  stall the loop either. A disconnect while `CreatePuppet` is in flight leaves
  the new puppet hydrated with no session bound. That is acceptable: puppets
  already stay resident after `quit` (nothing ever dehydrates them), so this is
  the normal state of an offline puppet. Spawned `create_puppet`/
  `resolve_puppet` contend with the tick for the world mutex only for short
  critical sections.
- In-flight tasks are bounded by live sessions: each session has at most one
  effect in flight, because the FSM's `Awaiting*` states drop input.
- `LoginBackend` gets the bounds needed to spawn (`Clone + Send + Sync +
  'static` at the spawn site). `DbBackend` derives `Clone` (`TenantDb` clone,
  `Arc` world, `PlaceKey`).

### argon2 concurrency cap

- One process-wide `Arc<tokio::sync::Semaphore>` with
  `MAX_CONCURRENT_CREDENTIAL_CHECKS = 4` permits is created once in `mudd`
  boot and handed to every tenant's `DbBackend`. It is acquired around
  `authenticate` and the register hash. *Claude's call:* argon2 defaults
  (`Argon2::default()`, `crates/mud-account/src/credential.rs:54`) use about
  19 MiB per hash, so 4 caps that at about 76 MiB for the whole process. A
  per-tenant semaphore would allow 4 × tenants. The permit is awaited inside
  the spawned task, never in the World loop.

### Logging

- No new `info`/`warn`. A refused attempt logs `debug!(session_id, "login
  attempt rate-limited")` with no IP and no username. A result dropped for a
  gone session logs at `debug`.
- Negative test: the source IP never appears in logs (`!logs_contain(ip)`).

## Tests (TDD)

- `RateLimiter`: a 5-per-60 s bucket forwards 5 at once, drops the 6th, and
  forwards one more after 12 s.
- `LoginLimiter`: same source blocked on the 6th; a second IPv4 source is
  unaffected; two IPv6 addresses in one /64 share a bucket, different /64s
  don't; an IPv4-mapped IPv6 address shares the plain IPv4 bucket; a drained
  entry is pruned.
- Session driver, with a fake backend that counts calls: 6 login attempts from
  one source within a minute, and the 6th yields `TooManyAttempts` while the
  backend count stays at 5. A registration counts once. Pipelined
  `connect`+password lines are still counted (the regression for the rejected
  gateway approach).
- Async: with a fake backend whose `authenticate` waits on a oneshot, a second
  session's input is answered and the tick keeps running while the first is
  pending. After the oneshot completes, the first session gets its result. A
  disconnect mid-flight drops the late result without error.
- Gateway: `SessionConnect.source` carries the peer IP (loopback test).
- Never-log: IP absent from logs.
- Existing session/gateway/world-loop tests are updated to the new
  `connect(session, source)` and `Routing::Login { pending, .. }` shapes.

## Docs, plan, journal

- `SPEC.md` §3.15.1.2 wording per *SPEC change*.
- `PLAN.md`: add this fix to M1 (the requirement was never planned).
- Docs: the player-visible refusal message goes on the Playing login page.
  `docs/docs/architecture/index.md` notes that login attempts are limited per
  source in the World, separately from mud-net's command limit. Verify with
  `uv run mkdocs build --strict`.
- Journal entry, with **Next:** the resume handshake must carry sources once
  resume is wired.

## Left to the builder

The exact `RateLimiter` constructor and period type; where pruning runs; the
`PendingEffect`/`on_effect` signatures and how `now` is threaded; the i18n key
name; how to share the `Routing::Login` handling between the input and effect
arms of the World loop.
