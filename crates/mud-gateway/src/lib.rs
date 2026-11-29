//! # Gateway — telnet listener bridged to a World over IPC
//!
//! [`serve`] accepts inbound telnet connections and bridges each to a World
//! over the session-multiplexed [`mud_ipc::Endpoint`]. It drives the resume
//! handshake, then runs an actor-style router task (sole owner of the endpoint
//! and the `SessionId → connection` registry) and one task per connection
//! (driving the telnet state machine and rate limiter). Generic over
//! [`Endpoint`]: `mudd` embeds it in-proc in single-process mode or drives it
//! over the unix socket in split mode (§2.1.1, §2.1.3).
//!
//! The Gateway holds no session state of its own beyond the live sockets and
//! their negotiated protocol state; session lifecycle lives in the World. On
//! IPC loss the gateway shuts down cleanly — holding connections open for a
//! reconnect is a later milestone (M7).

mod config;
mod connection;
mod error;
mod listener;
mod router;
mod session;

use std::io;
use std::time::{Duration, Instant};

use mud_ipc::{Endpoint, announce_sessions};
use mud_net::RateLimiter;
use mud_schema::{GatewayFrame, PeerAddr, WorldFrame};
use tokio::net::TcpListener;
use tokio::sync::mpsc;
use tracing::Instrument;

pub use config::GatewayConfig;
pub use error::GatewayError;

use crate::connection::run_connection;
use crate::listener::Listener;
use crate::router::run_router;
use crate::session::SessionMinter;

/// Bound on in-flight commands from all connections to the router.
/// Backpressure only: a full channel makes senders await, never drops.
const COMMAND_CAPACITY: usize = 256;

/// Pause after a non-client-induced accept failure.
const ACCEPT_ERROR_BACKOFF: Duration = Duration::from_millis(100);

/// Serves telnet clients on `listener`, bridging them to a World over
/// `endpoint`.
///
/// Drives the resume handshake (§2.1.3.2) first, then accepts connections
/// until the World closes the IPC channel (returns `Ok(())`) or a fatal error
/// occurs. A failed accept is logged and never fatal. `listener` is passed in
/// already bound so the caller controls the address. M1 assumes the World stays up: on IPC loss the gateway shuts down
/// rather than holding connections for a reconnect (that behavior is M7).
///
/// # Errors
///
/// [`GatewayError::Ipc`] if the handshake or IPC channel fails, and the
/// remaining variants per [`GatewayError`].
pub async fn serve<E>(
    listener: TcpListener,
    endpoint: E,
    config: GatewayConfig,
) -> Result<(), GatewayError>
where
    E: Endpoint<Outbound = GatewayFrame, Inbound = WorldFrame> + Send + 'static,
{
    serve_on(listener, endpoint, config).await
}

/// [`serve`] over any [`Listener`], so tests can script accept outcomes.
async fn serve_on<L, E>(
    listener: L,
    mut endpoint: E,
    config: GatewayConfig,
) -> Result<(), GatewayError>
where
    L: Listener,
    E: Endpoint<Outbound = GatewayFrame, Inbound = WorldFrame> + Send + 'static,
{
    // A fresh gateway holds no sessions; re-announcing a live set is the M7
    // reconnect path.
    announce_sessions(&mut endpoint, config.world_id, Vec::new()).await?;

    let (to_router, commands) = mpsc::channel(COMMAND_CAPACITY);
    let mut router = tokio::spawn(run_router(endpoint, commands));
    let minter = SessionMinter::new();

    loop {
        tokio::select! {
            finished = &mut router => {
                return finished.map_err(|err| GatewayError::RouterTask(Box::new(err)))?;
            }
            accepted = listener.accept() => {
                let (socket, addr) = match accepted {
                    Ok(accepted) => accepted,
                    Err(err) => {
                        on_accept_error(&err).await;
                        continue;
                    }
                };
                let session_id = minter.next()?;
                let limiter = RateLimiter::new(config.rate, config.burst, Instant::now());
                let span = tracing::info_span!("session", %session_id);
                // The peer IP is PII: logged exactly once, at debug, inside the
                // session span (which supplies session_id) for on-demand abuse
                // correlation — never at info, never repeated per-frame, and in
                // the same span as the matching "connection closed" (design §6).
                span.in_scope(|| tracing::debug!(peer = %addr, "connection accepted"));
                tokio::spawn(
                    run_connection(
                        socket,
                        session_id,
                        PeerAddr::new(addr.ip()),
                        to_router.clone(),
                        limiter,
                        config.palette.clone(),
                        config.tier,
                    )
                    .instrument(span),
                );
            }
        }
    }
}

/// Logs a failed accept and, unless the client caused it, pauses before the
/// next one. Never fatal: a broken accept must not end every session (§2.1.1).
async fn on_accept_error(err: &io::Error) {
    match err.kind() {
        // A client can trigger these at will; `error` would let it flood
        // operator logs.
        io::ErrorKind::ConnectionAborted
        | io::ErrorKind::ConnectionReset
        | io::ErrorKind::ConnectionRefused => tracing::debug!(error = %err, "accept failed"),
        // Typically fd exhaustion: the backoff keeps a persistent failure
        // from spinning the loop.
        _ => {
            tracing::error!(error = %err, "accept failed; backing off");
            tokio::time::sleep(ACCEPT_ERROR_BACKOFF).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::io;
    use std::net::SocketAddr;
    use std::num::NonZeroU64;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use mud_core::Palette;
    use mud_ipc::{InMemoryEndpoint, accept_resume, in_memory_pair};
    use mud_net::{Burst, SustainedRate, Tier};
    use mud_schema::WorldId;
    use tokio::io::DuplexStream;
    use tokio::time::timeout;
    use tracing_test::traced_test;

    use super::*;

    const TICK: Duration = Duration::from_secs(5);
    const DUPLEX_CAPACITY: usize = 1024;

    type Accepted = io::Result<(DuplexStream, SocketAddr)>;

    /// Replays scripted accept results, then never accepts again.
    struct ScriptedListener(Mutex<VecDeque<Accepted>>);

    impl Listener for ScriptedListener {
        type Stream = DuplexStream;

        async fn accept(&self) -> Accepted {
            let next = self
                .0
                .lock()
                .expect("script lock is never poisoned")
                .pop_front();
            match next {
                Some(result) => result,
                None => std::future::pending().await,
            }
        }
    }

    fn world_id() -> WorldId {
        WorldId::new(NonZeroU64::new(1).expect("world id literal is non-zero"))
    }

    fn config() -> GatewayConfig {
        GatewayConfig {
            world_id: world_id(),
            rate: SustainedRate::DEFAULT,
            burst: Burst::DEFAULT,
            palette: Arc::new(Palette::baseline()),
            tier: Tier::Ansi16,
        }
    }

    /// Runs a gateway whose listener fails once with `failure`, then accepts
    /// one client. Returns the client half (kept alive so the session stays
    /// open) and the World-side endpoint after the handshake.
    async fn boot_after_failure(
        failure: io::Error,
    ) -> (DuplexStream, InMemoryEndpoint<WorldFrame, GatewayFrame>) {
        let (client, server) = tokio::io::duplex(DUPLEX_CAPACITY);
        let peer: SocketAddr = "127.0.0.1:4000"
            .parse()
            .expect("literal is a socket address");
        let listener = ScriptedListener(Mutex::new(VecDeque::from([
            Err(failure),
            Ok((server, peer)),
        ])));
        let (gateway_end, mut world_end) = in_memory_pair();
        tokio::spawn(serve_on(listener, gateway_end, config()));
        timeout(TICK, accept_resume(&mut world_end, world_id()))
            .await
            .expect("handshake must complete promptly")
            .expect("handshake must succeed");
        (client, world_end)
    }

    async fn expect_connect(world_end: &mut InMemoryEndpoint<WorldFrame, GatewayFrame>) {
        let frame = timeout(TICK, world_end.recv())
            .await
            .expect("the client after the failed accept must connect promptly")
            .expect("endpoint must stay open")
            .expect("gateway must not close the channel");
        assert!(
            matches!(frame, GatewayFrame::Connect(_)),
            "the first frame after a failed accept is the next client's Connect, got {frame:?}"
        );
    }

    #[tokio::test]
    #[traced_test]
    async fn transient_accept_error_keeps_serving() {
        let (_client, mut world_end) = boot_after_failure(io::Error::other("fd limit")).await;
        expect_connect(&mut world_end).await;
        // Positive control: proves the gateway's events are captured, so the
        // negative log assertion in the client-induced test can fail.
        assert!(logs_contain("accept failed; backing off"));
    }

    #[tokio::test]
    #[traced_test]
    async fn client_induced_accept_error_keeps_serving() {
        let failure = io::Error::from(io::ErrorKind::ConnectionAborted);
        let (_client, mut world_end) = boot_after_failure(failure).await;
        expect_connect(&mut world_end).await;
        assert!(
            !logs_contain("ERROR"),
            "a client can trigger aborted accepts at will, so they must not reach operator logs"
        );
    }
}
