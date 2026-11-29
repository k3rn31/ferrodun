# Gateway Accept Resilience Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A failed `accept()` never ends `serve`; the gateway logs, backs off when needed, and keeps accepting (#77).

**Architecture:** Public `serve(TcpListener, …)` keeps its signature and delegates to a `pub(crate)` generic loop over a crate-internal `Listener` trait (impl for `TcpListener`, plus a test mock). Accept errors are classified: client-induced → `debug`, no delay; otherwise → `error` + 100 ms sleep.

**Tech Stack:** Rust, tokio, tracing, mud-ipc in-memory endpoint for tests.

**Spec:** `docs/superpowers/specs/2026-11-29-gateway-accept-resilience-design.md`

## Global Constraints

- No `unwrap`; `expect` only in tests with a descriptive message; no lint suppression without `// LINT:`.
- Logging: never log the peer address outside the existing single `debug`; `error` only where an operator must act.
- VCS is jj: commit with `jj commit -m …`, never git branches.
- `cargo clippy --workspace --all-targets` and `cargo test --workspace` must be clean.

## Review Focus

- Persistent non-transient error (e.g. `EBADF`): must not spin — the 100 ms backoff bounds it to ~10 logs/s. Covered by the `error` branch; no extra test (would need timing assertions).
- Client-induced error flood: must not log at `error`. Pinned by test `client_induced_accept_error_keeps_serving`.
- Router dies while backing off: `serve` must still return, ≤100 ms late. Accepted per spec; no test.

---

### Task 1: Accept loop survives errors

**Files:**
- Create: `crates/mud-gateway/src/listener.rs`
- Modify: `crates/mud-gateway/src/lib.rs:42-101` (split `serve`, add tests module)
- Modify: `crates/mud-gateway/src/error.rs` (remove `Accept` variant; fix type doc "the listener or the IPC channel" → "the IPC channel")
- Modify: `.claude/JOURNAL.md` (append entry)

**Interfaces:**
- Produces (crate-internal, `listener.rs`):
  ```rust
  pub(crate) trait Listener {
      type Stream: AsyncRead + AsyncWrite + Unpin + Send + 'static;
      fn accept(&self) -> impl Future<Output = io::Result<(Self::Stream, SocketAddr)>> + Send;
  }
  impl Listener for TcpListener { type Stream = TcpStream; /* delegates */ }
  ```
- Produces (`lib.rs`): `pub(crate) async fn serve_on<L, E>(listener: L, endpoint: E, config: GatewayConfig) -> Result<(), GatewayError>` where `L: Listener`, same `E` bound as `serve`. `serve` becomes a one-line delegate. Constant `ACCEPT_ERROR_BACKOFF: Duration = Duration::from_millis(100)`.

- [ ] **Step 1: Write the failing tests** in `#[cfg(test)] mod tests` at the bottom of `lib.rs`.

  Mock: `ScriptedListener` holding `Mutex<VecDeque<io::Result<(DuplexStream, SocketAddr)>>>`; `accept` pops the next item, or awaits `std::future::pending()` when empty. Build with `tokio::io::duplex(1024)`; keep the client half alive in the test.

  Helper boots `serve_on(mock, gateway_end, config)` via `tokio::spawn`, runs `accept_resume(&mut world_end, world_id())` (copy `config()`/`world_id()` shape from `tests/loopback.rs`).

  ```rust
  #[tokio::test]
  async fn transient_accept_error_keeps_serving() {
      // script: [Err(io::Error::from_raw_os_error(libc-free EMFILE = 24)), Ok(duplex stream)]
      // assert: within 5 s, world_end.recv() yields GatewayFrame::Connect(_)
  }

  #[tokio::test]
  async fn client_induced_accept_error_keeps_serving() {
      // script: [Err(io::ErrorKind::ConnectionAborted.into()), Ok(duplex stream)]
      // assert: GatewayFrame::Connect(_) arrives within 5 s
      // assert (tracing-test #[traced_test]): !logs_contain("ERROR")
  }
  ```
  Use `io::Error::other("fd limit")` instead of a raw errno if `from_raw_os_error(24)` reads as a magic number — any kind outside the client-induced set exercises the `error` branch.

- [ ] **Step 2: Run tests to verify they fail**

  Run: `cargo test -p mud-gateway --lib`
  Expected: compile failure (`serve_on` / `Listener` undefined).

- [ ] **Step 3: Implement**

  - `listener.rs`: the trait and `TcpListener` impl above; doc comment says it is the seam for testing accept failures.
  - `lib.rs`: move the loop into `serve_on`. Replace line 78 with a `match`: `Ok((socket, addr))` → existing body; `Err(err)` → `on_accept_error(&err).await`.
  - `async fn on_accept_error(err: &io::Error)`: match `err.kind()` — `ConnectionAborted | ConnectionReset | ConnectionRefused` → `tracing::debug!(error = %err, "accept failed")`; everything else → `tracing::error!(error = %err, "accept failed; backing off")` then `tokio::time::sleep(ACCEPT_ERROR_BACKOFF).await`. Comment the why (client can trigger the first set at will; backoff stops fd-exhaustion spinning).
  - `serve` docs: drop `[GatewayError::Accept]` from `# Errors`; state that accept errors are logged and never fatal.
  - `error.rs`: delete `Accept` variant.

- [ ] **Step 4: Run tests and lints**

  Run: `cargo test --workspace && cargo clippy --workspace --all-targets`
  Expected: all pass, no warnings.

- [ ] **Step 5: Journal + commit**

  Append to `.claude/JOURNAL.md`:
  ```markdown
  ## 2026-11-29 — Gateway survives accept() errors (#77)

  - **Spec:** §2.1.1 — connection failures are per-connection, not gateway-wide
  - **Done:** accept errors logged (client-induced at debug, others at error + 100 ms backoff) and never end `serve`; crate-internal `Listener` seam; removed `GatewayError::Accept`
  - **Verify:** `cargo test -p mud-gateway` (scripted-listener tests), clippy clean
  - **Next:** connection cap / pre-login timeout (fd-exhaustion root cause) — propose issue
  ```
  Run: `jj commit -m "fix(gateway): keep accepting after accept() errors (#77)"`
