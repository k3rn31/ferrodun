# Gateway survives accept() errors (#77) — design

## Intent

One failed `accept()` currently ends `serve` (`crates/mud-gateway/src/lib.rs:78`),
which ends the tenant task and, via `mudd`'s first-finished-task exit, the whole
process. Reachable unauthenticated by exhausting file descriptors. Per §2.1.1 a
connection-level failure must stay per-connection.

## Goals / non-goals

- Goal: no accept error ever makes `serve` return; the gateway keeps accepting.
- Non-goal: connection caps or pre-login timeouts (the fd-exhaustion root cause);
  `mudd` task-supervision changes. Separate issues if wanted.

## Approaches considered

1. **Crate-internal accept trait (picked).** Public `serve(TcpListener, …)`
   unchanged; it delegates to a `pub(crate)` generic loop over a small
   `Listener` trait, implemented for `TcpListener` and by a test mock that fails
   once then accepts. Tests exactly the behavior the issue asks for; the trait is
   a real seam (mocking), not code organization.
2. Extract only an error-classification helper and unit-test it. Smallest, but
   nothing proves the loop keeps running.
3. Real fd exhaustion via a lowered rlimit in an integration test. Realistic but
   flaky and OS-dependent.

## Design

- `trait Listener` (pub(crate)): `type Stream: AsyncRead + AsyncWrite + Unpin + Send + 'static`;
  `fn accept(&self) -> impl Future<Output = io::Result<(Self::Stream, SocketAddr)>> + Send`.
  Impl for `TcpListener`. `run_connection` is already generic over the stream.
- On `Err(e)` from accept, the loop logs and continues, never returns:
  - client-induced kinds (`ConnectionAborted`, `ConnectionReset`,
    `ConnectionRefused`): `debug`, no delay — a client can trigger these at will,
    so `error` would let it flood operator logs (logging strategy: `debug` for
    per-session diagnostics). *Builder's call, refinement of the issue's
    "error on all".*
  - anything else (e.g. `EMFILE`/`ENFILE`): `error` (operator must act) and
    sleep `ACCEPT_ERROR_BACKOFF` = 100 ms so the loop cannot spin.
  - The sleep is inside the accept arm, so router termination is noticed at
    most 100 ms late — acceptable.
- Remove `GatewayError::Accept` (no producer left) and its `# Errors` mention;
  update the `GatewayError` doc that says `serve` fails when "the listener" is
  unusable.

## Tests

Unit test in `lib.rs` (needs pub(crate) access): mock listener yields one
`Err(EMFILE-like)` then a `tokio::io::duplex` stream; assert the gateway goes
on to serve that connection (e.g. a session-open frame reaches the in-memory
World endpoint). Optionally a second case for a `ConnectionAborted` error.

## Left to the builder

Exact mock shape and which observable proves "the next client connects".
