# Login Rate Limit + Non-Blocking Login Effects Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Cap credential checks at 5 per source per minute and take every login-path backend call off the tenant World loop (#78).

**Architecture:** The gateway stamps each `SessionConnect` with the peer IP (`PeerAddr`). The session driver (`mud-engine`) stops awaiting the backend. `on_input`/`on_effect` become synchronous and return a `PendingEffect`, which the World loop spawns into a `JoinSet`. The result comes back through `on_effect`. Before handing out an `Authenticate`/`Register` effect, the driver checks a per-source `LoginLimiter`; a refusal is fed straight back to the FSM as `EffectResult::RateLimited`. A process-wide semaphore in `mudd` caps concurrent argon2 work.

**Tech Stack:** Rust, tokio (`JoinSet`, `Semaphore`), serde/postcard frames, `tracing-test`.

**Spec:** `docs/superpowers/specs/2026-11-29-login-rate-limit-async-effects-design.md`. Read it first.

## Global Constraints

- Login limit default: **5 attempts per source per 60 s**, leaky bucket; separate from the §2.1.1 command limiter (10/s, burst 20), which stays unchanged.
- Source key: IPv4 as is; IPv4-mapped IPv6 → plain IPv4; other IPv6 masked to **/64**.
- Only `Authenticate` and `Register` effects count; a registration costs **one** attempt.
- `MAX_CONCURRENT_CREDENTIAL_CHECKS = 4`, one semaphore for the whole process.
- Refusal copy (i18n key `session.too-many-attempts`): `Too many login attempts. Try again later.`
- Peer IP never logged by the World; `PeerAddr` has no `Display` and a redacting `Debug`.
- Project rules (CLAUDE.md): no `unwrap`; `expect` only in tests; newtypes across public APIs; no lint suppression without `// LINT:`; deps via `cargo add`; pure crates (`mud-engine`, `mud-session`, `mud-schema`) emit only the logs they already emit plus the `debug` events named here.
- VCS is **jj**: commit with `jj commit -m "<msg>"`.
- CLAUDE.md "Prose and world text": run the `humanizer:humanizer` skill on the new player-facing message (Task 4) and on all docs prose (Task 7). Change only the prose, never keys or code.
- Every task ends with `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` green.

## Review Focus

1. **Pipelined input** (`login alice\nwrong\n` in one TCP write, repeated): attempts past the 5th per minute are refused. Pinned in Task 6 (`pipelined_login_attempts_are_rate_limited`).
2. **Disconnect while an effect is in flight**: the late result is dropped silently, with no panic and no output for a dead session. Pinned in Task 5 (`a_result_for_a_disconnected_session_is_dropped`).
3. **Refusal while echo is suppressed**: the client's echo comes back on, so the player can see what they type next. Pinned in Task 4 (`rate_limited_login_returns_to_anon_and_restores_echo`).
4. **Dual-stack listener**: an IPv4 client that shows up as `::ffff:a.b.c.d` shares the plain IPv4 bucket rather than one huge /64. Pinned in Task 3 (`ipv4_mapped_v6_shares_the_v4_bucket`).
5. **Another session during a slow login**: a second session is answered while the first one's effect is still pending. Pinned in Task 5 (`a_second_session_is_served_while_the_first_is_pending`).

---

### Task 1: `PeerAddr` on `SessionConnect`, filled by the gateway

**Files:**
- Modify: `crates/mud-schema/src/session.rs` (add `PeerAddr`), `crates/mud-schema/src/lib.rs` (re-export), `crates/mud-schema/src/frame.rs:111-114` (`SessionConnect.source`), `crates/mud-schema/src/codec.rs:90` (test fixture)
- Modify: `crates/mud-gateway/src/connection.rs:43-67` (new `source: PeerAddr` param, put into the Connect frame), `crates/mud-gateway/src/lib.rs:96-118` (pass `PeerAddr::new(addr.ip())`), `crates/mud-gateway/src/router.rs:149,246,259` (test fixtures), `crates/mud-gateway/src/connection.rs` tests (`spawn_connection` helper)
- Modify: `crates/mudd/src/world_loop.rs:70` only if it fails to compile (pattern uses `connect.session_id`, so it should not)
- Test: `crates/mud-schema/src/session.rs` tests, `crates/mud-gateway/tests/loopback.rs`

**Interfaces:**
- Produces: `mud_schema::PeerAddr` with `PeerAddr::new(ip: std::net::IpAddr) -> Self`, `PeerAddr::ip(&self) -> IpAddr`; derives `Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize`; manual `Debug` printing `PeerAddr(<redacted>)`. `SessionConnect { session_id: SessionId, source: PeerAddr }`.

- [ ] **Step 1: Write the failing tests**
  - `session.rs`: `peer_addr_debug_redacts_the_ip`, asserting that `format!("{:?}", PeerAddr::new("203.0.113.7".parse().expect("ip")))` does not contain `"203.0.113.7"`.
  - `codec.rs`: extend the existing Connect round-trip fixture with `source: PeerAddr::new(Ipv4Addr::LOCALHOST.into())`; it must round-trip equal.
  - `loopback.rs`: `connect_frame_carries_the_peer_ip`. Connect a real `TcpStream` to the served listener, receive the first `GatewayFrame::Connect` on the world end, and assert `connect.source.ip() == IpAddr::V4(Ipv4Addr::LOCALHOST)`. Follow the file's existing setup helpers.
- [ ] **Step 2: Run** `cargo test -p mud-schema -p mud-gateway`. Expected: compile errors (`PeerAddr` not found).
- [ ] **Step 3: Implement** `PeerAddr` and the field, then thread `source` through `run_connection(socket, session_id, source, to_router, limiter, palette, tier)`. Update every fixture listed above.
- [ ] **Step 4: Run** `cargo test -p mud-schema -p mud-gateway && cargo build --workspace`. Expected: PASS and the workspace builds.
- [ ] **Step 5: Commit** `jj commit -m "feat(schema): carry the peer address on SessionConnect (#78)"`

### Task 2: `RateLimiter` expressible per minute

**Files:**
- Modify: `crates/mud-net/src/ratelimit.rs`, `crates/mud-net/src/lib.rs` (re-export)

**Interfaces:**
- Produces: `mud_net::RefillPeriod` (newtype over a non-zero `Duration`), with `RefillPeriod::new(d: Duration) -> Option<Self>` (`None` for zero) and `pub const MINUTE: Self`. `RateLimiter::draining(capacity: Burst, period: RefillPeriod, now: Instant) -> Self`: holds `capacity` and drains `capacity` per `period`. Also `RateLimiter::is_drained(&self, now: Instant) -> bool`: true once the level would be 0 at `now`, without mutating. `RateLimiter::new` and its behavior stay unchanged.

- [ ] **Step 1: Write the failing tests** in `ratelimit.rs`:
  - `five_per_minute_forwards_five_then_drops`: `draining(Burst::new(5), RefillPeriod::MINUTE, t0)`, 5× `Forward` at `t0`, then `Drop`.
  - `five_per_minute_refills_one_slot_every_12_seconds`: after filling, at `t0 + 12s` one `Forward` and then `Drop`.
  - `zero_refill_period_is_rejected`: `RefillPeriod::new(Duration::ZERO).is_none()`.
  - `is_drained_after_a_full_period`: filled at `t0`; `!is_drained(t0)`; `is_drained(t0 + 60s)`.
- [ ] **Step 2: Run** `cargo test -p mud-net ratelimit`. Expected: compile errors.
- [ ] **Step 3: Implement.** Store `drain_per_sec` as `capacity / period.as_secs_f64()`; `new` keeps computing it from `SustainedRate`. `MINUTE` needs a const non-zero `Duration` (`Duration::from_secs(60)` is const); the private field makes zero unrepresentable except through `new`.
- [ ] **Step 4: Run** `cargo test -p mud-net`. Expected: PASS, including the four existing tests.
- [ ] **Step 5: Commit** `jj commit -m "feat(net): rate limiter with a configurable refill period (#78)"`

### Task 3: Per-source `LoginLimiter`

**Files:**
- Create: `crates/mud-engine/src/session/login_limit.rs`
- Modify: `crates/mud-engine/src/session/mod.rs` (`mod login_limit;`), `crates/mud-engine/Cargo.toml` (`cargo add -p mud-engine mud-net --path crates/mud-net`)

**Interfaces:**
- Consumes: `PeerAddr::ip` (Task 1); `RateLimiter::draining`, `is_drained`, `RefillPeriod::MINUTE`, `Burst`, `Decision` (Task 2).
- Produces (crate-private): `pub(crate) struct LoginLimiter`; `LoginLimiter::new() -> Self` (5 / `RefillPeriod::MINUTE`); `LoginLimiter::check(&mut self, source: PeerAddr, now: Instant) -> Decision`. A private `SourceKey` (enum `V4(Ipv4Addr)` / `V6Net(u64)`, the top 64 bits) derived from `PeerAddr`.

- [ ] **Step 1: Write the failing tests** in `login_limit.rs`:
  - `sixth_attempt_from_one_source_is_dropped`: 5 `Forward` then `Drop` for `203.0.113.7` at `t0`.
  - `a_second_source_is_unaffected`: after `203.0.113.7` is exhausted, `198.51.100.1` → `Forward`.
  - `v6_addresses_in_one_64_share_a_bucket`: `2001:db8::1` ×5, then `2001:db8::ffff` → `Drop`.
  - `v6_addresses_in_different_64s_do_not`: after exhausting `2001:db8::1`, `2001:db8:0:1::1` → `Forward`.
  - `ipv4_mapped_v6_shares_the_v4_bucket`: exhaust `192.0.2.1`; `::ffff:192.0.2.1` → `Drop`.
  - `drained_sources_are_pruned`: exhaust 3 sources at `t0`, then one `check` from a fourth at `t0 + 61s`; a `#[cfg(test)] fn tracked(&self) -> usize` returns 1.
- [ ] **Step 2: Run** `cargo test -p mud-engine login_limit`. Expected: compile errors.
- [ ] **Step 3: Implement** with a `HashMap<SourceKey, RateLimiter>`. Map an IP with `Ipv6Addr::to_ipv4_mapped` first. In `check`, run `retain(|_, l| !l.is_drained(now))` before the lookup, but only when at least 1 s has passed since the last sweep (store `last_sweep: Instant`), so a burst stays O(1) amortized.
- [ ] **Step 4: Run** `cargo test -p mud-engine login_limit`. Expected: PASS.
- [ ] **Step 5: Commit** `jj commit -m "feat(engine): per-source login attempt limiter (#78)"`

### Task 4: FSM learns `RateLimited`

**Files:**
- Modify: `crates/mud-session/src/effect.rs` (variant), `crates/mud-session/src/fsm.rs:369-430` (`dispatch_effect` arms), `crates/mud-session/src/message.rs` (variant), `crates/mud-engine/src/session/render.rs:17-60` (kind + render), `crates/mud-i18n/src/catalog.rs:111,203` (key in the catalog and in the key-coverage list)

**Interfaces:**
- Produces: `EffectResult::RateLimited`, doc "The attempt was refused before reaching the backend (§3.15.1.2)". `SessionMessage::TooManyAttempts` (`OutputKind::Line`).

- [ ] **Step 1: Write the failing tests** in `fsm.rs`:
  - `rate_limited_login_returns_to_anon_and_restores_echo`: drive `login alice` (its transition has `echo == Some(InputEcho::Suppressed)`), then a password line. That transition has `echo == Some(InputEcho::Enabled)`: `AwaitingAuth` does not collect a secret, so echo comes back the moment the password is captured. `on_effect(EffectResult::RateLimited)` then returns `messages == [SessionMessage::TooManyAttempts]`, `effect.is_none()`, `echo.is_none()`, and the FSM is back in `Anon`: a following `login bob` yields `PasswordPrompt` again.
  - `rate_limited_register_returns_to_anon`: same, through `register alice` / pw / pw into `AwaitingRegister`.
  - In `render.rs`, follow the existing test at line 93: `TooManyAttempts` renders `"Too many login attempts. Try again later."` at `Locale::EN`.
- [ ] **Step 2: Run** `cargo test -p mud-session -p mud-engine render`. Expected: compile errors.
- [ ] **Step 3: Implement** the arms `(State::AwaitingAuth | State::AwaitingRegister, EffectResult::RateLimited) => Transition::message(SessionMessage::TooManyAttempts)`; the state is already `Anon` from the `mem::replace`. Add the catalog entry `("session.too-many-attempts", "Too many login attempts. Try again later.")`, after running the copy through `humanizer:humanizer`. If it changes the copy, update the Global Constraints line and the Task 6 test to match.
- [ ] **Step 4: Run** `cargo test -p mud-session -p mud-engine -p mud-i18n`. Expected: PASS.
- [ ] **Step 5: Commit** `jj commit -m "feat(session): rate-limited login result and message (#78)"`

### Task 5: Session driver returns effects instead of awaiting them

**Files:**
- Modify: `crates/mud-engine/src/session/mod.rs` (API below; `drive`/`perform` rework; unit tests at 415-897), `crates/mud-engine/src/session/resolver.rs` tests (113,137,179), `crates/mud-engine/tests/session_login.rs`, `crates/mud-engine/src/lib.rs` (re-export `PendingEffect`, `CompletedEffect`)

**Interfaces:**
- Consumes: `LoginLimiter` (Task 3), `EffectResult::RateLimited` (Task 4), `PeerAddr` (Task 1).
- Produces:
  - `SessionService::connect(&mut self, session: SessionId, source: PeerAddr) -> Vec<SessionOutput>`
  - `SessionService::on_input(&mut self, session: SessionId, line: &str, now: Instant) -> Routing`: **sync, no backend parameter.**
  - `SessionService::on_effect(&mut self, done: CompletedEffect, now: Instant) -> Routing`. Returns `Routing::Unknown` and logs `debug!(session_id, "effect result for a gone session dropped")` when the session is no longer in `Login` state.
  - `Routing::Login { outputs, close, bound, pending: Option<PendingEffect> }`
  - `pub struct PendingEffect` (private fields `session`, `effect`), `#[must_use]`. Method: `pub async fn run(self, backend: &impl LoginBackend) -> CompletedEffect`.
  - `pub struct CompletedEffect` (private fields `session: SessionId`, `result: EffectResult`), `#[must_use]`; `fn session(&self) -> SessionId`.
  - The per-session source lives with the FSM: `SessionState::Login { fsm, source }`, or a parallel field; implementer's choice.

- [ ] **Step 1: Write the failing tests** (unit tests in `mod.rs`; reuse `FakeBackend`/`CountingBackend`). Add a helper `async fn settle(svc, routing, backend, now) -> Routing` that loops `while let Some(p) = pending { routing = svc.on_effect(p.run(backend).await, now) }` and concatenates outputs, then port the existing tests onto it.
  - `on_input_hands_out_the_auth_effect_without_calling_the_backend`: after `login alice` + password, `pending.is_some()` and `CountingBackend` reports 0 calls.
  - `sixth_login_attempt_is_refused_without_reaching_the_backend`: one source; 6 sessions (or one session retrying) each run login + wrong password + `settle`. The 6th output contains `Too many login attempts`, the 6th routing's `pending.is_none()`, and the authenticate count is 5.
  - `a_second_source_is_not_limited`: after exhausting source A, a session from source B gets `pending.is_some()`.
  - `a_registration_costs_one_attempt`: 1 registration (register + pw + pw, settled) plus 4 logins forward; the 6th check is refused.
  - `a_second_session_is_served_while_the_first_is_pending`: session 1 reaches `pending`, which is held unrun; session 2's `help` returns output; then running session 1's pending and calling `on_effect` yields the login-failed text.
  - `a_result_for_a_disconnected_session_is_dropped`: get `pending` for session 1, call `disconnect(sid(1))`, run it; `on_effect` returns `Routing::Unknown`.
  - `a_rate_limited_attempt_logs_no_ip` (`#[traced_test]`): source `203.0.113.7`; after the refusal, `logs_contain("rate-limited")` and `!logs_contain("203.0.113.7")`.
- [ ] **Step 2: Run** `cargo test -p mud-engine`. Expected: compile errors / failures.
- [ ] **Step 3: Implement.** `drive` becomes sync. When the transition carries an `Authenticate`/`Register` effect, run `limiter.check(source, now)`. On `Drop`, log `debug!(session_id = %session, "login attempt rate-limited")`, feed `EffectResult::RateLimited` into `fsm.on_effect`, and keep looping. On `Forward`, or for other effects, flush outputs and return `pending: Some(PendingEffect { .. })`. `on_effect` re-enters the same loop from `fsm.on_effect(done.result)`. Move `perform` to `PendingEffect::run`, keeping its logging verbatim. Put `LoginLimiter` in `SessionService` (built in `new`). Port the tests in `resolver.rs` and `tests/session_login.rs` to the new signatures, using a fixed test `PeerAddr`.
- [ ] **Step 4: Run** `cargo test -p mud-engine && cargo clippy -p mud-engine --all-targets -- -D warnings`. Expected: PASS. (`mudd` will not compile until Task 6; that's expected.)
- [ ] **Step 5: Commit** `jj commit -m "refactor(engine): session driver returns login effects instead of awaiting them (#78)"`

### Task 6: World loop spawns effects; process-wide argon2 cap

**Files:**
- Modify: `crates/mudd/src/backend.rs` (Clone + semaphore), `crates/mudd/src/boot.rs:33-63` (one semaphore before the tenant loop), `crates/mudd/src/world_loop.rs` (JoinSet arm, shared routing handler, `connect` with source)
- Test: `crates/mudd/src/backend.rs` tests, `crates/mudd/tests/telnet_login.rs`

**Interfaces:**
- Consumes: Task 5's API; `SessionConnect.source` (Task 1).
- Produces: `pub const MAX_CONCURRENT_CREDENTIAL_CHECKS: usize = 4` in `backend.rs`. `DbBackend::new(db, world, start_room, credential_checks: Arc<tokio::sync::Semaphore>)`. `#[derive(Clone)] DbBackend`.

- [ ] **Step 1: Write the failing tests**
  - `backend.rs`: `authenticate_waits_for_a_credential_permit`. Build `DbBackend` with `Arc::new(Semaphore::new(0))`; `tokio::time::timeout(Duration::from_millis(100), backend.authenticate(..))` returns `Err(Elapsed)`. Then `add_permits(1)`, and the same call completes. Update the existing round-trip test to pass `Semaphore::new(MAX_CONCURRENT_CREDENTIAL_CHECKS)`.
  - `telnet_login.rs`: `pipelined_login_attempts_are_rate_limited`. Boot a single tenant and register `alice` over one connection in the usual way; that registration uses 1 of 127.0.0.1's 5 attempts (say so in a comment). Then, on one connection, send `login alice\r\nwrong\r\n` as **one write**, four times, reading `Login failed.` after each. The fifth write must be answered with `Too many login attempts. Try again later.` Use the `common` helpers.
- [ ] **Step 2: Run** `cargo test -p mudd`. Expected: compile errors.
- [ ] **Step 3: Implement**
  - `DbBackend`: acquire `self.credential_checks.acquire().await` (map `AcquireError` to `BackendError` with `error!`) around the `Accounts::authenticate` call and around the register hash only.
  - `boot`: `let credential_checks = Arc::new(Semaphore::new(MAX_CONCURRENT_CREDENTIAL_CHECKS));` before `for entry`, cloned into each `DbBackend::new`.
  - `world_loop::run`: `let mut effects: JoinSet<CompletedEffect> = JoinSet::new();`. Add a new select arm `Some(joined) = effects.join_next(), if !effects.is_empty()`. `joined.context("login effect task panicked")?` is fatal (design: fail-stop). Then `let routing = rt.sessions.on_effect(done, Instant::now());` and handle it. `Connect` calls `rt.sessions.connect(connect.session_id, connect.source)`.
  - Extract the existing `Routing::Login { .. }` body of `handle_input` into `async fn handle_login(endpoint, rt, effects: &mut JoinSet<CompletedEffect>, session_id, outputs, close, bound, pending) -> anyhow::Result<()>`, used by both the input and the effect arms. When `pending` is `Some`, call `let backend = rt.backend.clone(); effects.spawn(async move { p.run(&backend).await });`. `handle_input` calls `on_input(.., Instant::now())` without awaiting. Treat a `Routing::Unknown` from `on_effect` as a no-op.
- [ ] **Step 4: Run** `cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings`. Expected: PASS, including the existing `telnet_login` and `presence` tests.
- [ ] **Step 5: Commit** `jj commit -m "fix(mudd): spawn login effects off the World loop and cap argon2 concurrency (#78)"`

### Task 7: SPEC, PLAN, docs, journal

**Files:**
- Modify: `SPEC.md:1946-1949`, `PLAN.md` (M1 section: one entry for this fix, referencing #78), `docs/docs/playing/getting-started.md` (one line: after 5 failed attempts per minute you'll see the refusal message; wait and retry), `docs/docs/architecture/sessions.md` (a short note: login attempts are limited per source by the World before credential verification, separately from mud-net's per-session command limit; login backend calls run off the World loop), `.claude/JOURNAL.md`

- [ ] **Step 1:** Replace the SPEC sentence with the exact wording in the design doc's *SPEC change* section.
- [ ] **Step 2:** Edit PLAN.md and the docs pages as listed. Pin every docs claim to code from Tasks 1–6. Run `humanizer:humanizer` on the new docs prose.
- [ ] **Step 3: Run** `cd docs && uv run mkdocs build --strict`. Expected: builds with no warnings.
- [ ] **Step 4:** Append the journal entry (format in CLAUDE.md). **Spec:** §3.15.1.2. **Next:** the resume handshake must carry `PeerAddr` once resume with live sessions is wired; no operator knob for the login rate yet.
- [ ] **Step 5: Commit** `jj commit -m "docs: login rate limit per source (§3.15.1.2, #78)"`
