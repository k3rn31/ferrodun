//! Per-tenant World loop: ticks the durable scheduler and routes gateway
//! frames to the session driver and command pipeline (design §6).

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::Instant;

use anyhow::Context;
use mud_cmd::Command;
use mud_core::{MutationCommand, StyledText, TICK_PERIOD, TickEvent, World};
use mud_db::PersistentWorld;
use mud_engine::{
    CompletedEffect, LoginOutput, PendingEffect, Pipeline, PipelineError, Routing,
    SessionDisposition, SessionService,
};
use mud_i18n::Locale;
use mud_ipc::{Endpoint, InMemoryEndpoint, accept_resume};
use mud_schema::{GatewayFrame, SessionClose, SessionId, SessionInput, WorldFrame, WorldId};
use tokio::sync::Mutex;
use tokio::task::JoinSet;
use tokio::time::MissedTickBehavior;

use crate::backend::DbBackend;
use crate::places::WorldPlaces;

/// One tenant's assembled service stack (design §Boot): the durable world plus
/// the session, command, and place machinery that [`run`] threads through the
/// tick/route loop and into [`handle_input`].
pub struct TenantRuntime {
    pub world: Arc<Mutex<PersistentWorld>>,
    pub backend: DbBackend,
    pub sessions: SessionService,
    pub pipeline: Pipeline,
    pub builtins: Vec<Command>,
    pub places: WorldPlaces,
    /// Tenant locale presence announcements render in (§3.14.6).
    pub locale: Locale,
}

/// Drives one tenant's World: ticks the durable scheduler and routes gateway
/// frames arriving over `endpoint` to the session driver and command
/// pipeline. Returns `Ok(())` when the gateway closes the channel cleanly;
/// any other outcome is a fatal, fail-stop error (design §8).
///
/// Login backend I/O (argon2, account DB, puppet hydration) runs in spawned
/// tasks whose results re-enter the loop as events, so a slow login never
/// stalls ticks or other sessions.
///
/// # Errors
///
/// Returns an error if the resume handshake fails, the durable tick fails, the
/// IPC channel faults, a login effect task panics, or the per-run command-id
/// space is exhausted.
pub async fn run(
    mut endpoint: InMemoryEndpoint<WorldFrame, GatewayFrame>,
    world_id: WorldId,
    mut rt: TenantRuntime,
) -> anyhow::Result<()> {
    let live = accept_resume(&mut endpoint, world_id)
        .await
        .context("ipc resume handshake")?;
    anyhow::ensure!(
        live.is_empty(),
        "a fresh gateway must announce no live sessions"
    );

    let mut in_flight = InFlight::default();
    let mut ticker = tokio::time::interval(TICK_PERIOD);
    ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            _ = ticker.tick() => {
                // Fail-stop on DbError: `?` ends the loop, `run` returns Err,
                // main exits non-zero, the supervisor restarts (design §8).
                let events = rt.world.lock().await.tick().await.context("durable tick")?;
                for event in events {
                    log_tick_event(&event);
                }
            }
            Some(joined) = in_flight.tasks.join_next(), if !in_flight.tasks.is_empty() => {
                // A panicking backend is a bug; failing stop beats stranding
                // the session in a waiting state forever (design §8).
                let done = joined.context("login effect task panicked")?;
                let session_id = done.session();
                let held = in_flight.finish(session_id);
                let routing = rt.sessions.on_effect(done, Instant::now());
                handle_routing(&mut endpoint, &mut rt, &mut in_flight, session_id, routing).await?;
                replay(&mut endpoint, &mut rt, &mut in_flight, session_id, held).await?;
            }
            frame = endpoint.recv() => match frame.context("ipc recv")? {
                None => return Ok(()), // gateway closed cleanly
                Some(GatewayFrame::Connect(connect)) => {
                    for output in rt.sessions.connect(connect.session_id, connect.source) {
                        endpoint.send(WorldFrame::Output(output)).await.context("send output")?;
                    }
                }
                Some(GatewayFrame::Disconnect(disconnect)) => {
                    in_flight.forget(disconnect.session_id);
                    handle_disconnect(&mut endpoint, &mut rt, disconnect.session_id).await?;
                }
                Some(GatewayFrame::Input(input)) => {
                    if let Some(input) = in_flight.hold(input) {
                        handle_input(&mut endpoint, &mut rt, &mut in_flight, input).await?;
                    }
                }
                Some(GatewayFrame::Resume(_)) => {
                    tracing::debug!("unexpected mid-stream resume frame dropped");
                }
                Some(_) => {
                    // INVARIANT: GatewayFrame is #[non_exhaustive]; a future
                    // variant this build doesn't know is treated as fatal
                    // rather than silently dropped.
                    anyhow::bail!("unknown gateway frame variant");
                }
            }
        }
    }
}

/// Maps one pre-login output item onto its IPC frame.
fn frame_of(output: LoginOutput) -> WorldFrame {
    match output {
        LoginOutput::Text(output) => WorldFrame::Output(output),
        LoginOutput::Echo(echo) => WorldFrame::Echo(echo),
    }
}

/// Logs one tick event. Precondition failures and rejections are routine
/// gameplay outcomes on the 20 Hz hot path — `trace`, never `warn`, or a
/// blocked action floods the log (design §3). Effect/precondition payloads
/// are omitted: they are `#[non_exhaustive]` and a future variant may carry
/// player text (design §6 never-log rules).
fn log_tick_event(event: &TickEvent) {
    match event {
        TickEvent::Created { entity } => tracing::debug!(?entity, "entity created"),
        TickEvent::PreconditionFailed { .. } => tracing::trace!("tick precondition failed"),
        TickEvent::Rejected { error, .. } => tracing::trace!(%error, "tick effect rejected"),
        // INVARIANT: TickEvent is #[non_exhaustive]; an unknown variant means
        // this build disagrees with itself — an operator-actionable fault.
        _ => tracing::error!("unrecognized tick event"),
    }
}

/// Sends a pre-login routing's output, echo changes, spawn announcement and
/// close, and spawns the effect it hands out, if any. Shared by fresh input
/// and finished effects so both paths behave identically. A routing for a
/// session that is gone (or already in-world) needs nothing.
async fn handle_routing(
    endpoint: &mut InMemoryEndpoint<WorldFrame, GatewayFrame>,
    rt: &mut TenantRuntime,
    in_flight: &mut InFlight,
    session_id: SessionId,
    routing: Routing,
) -> anyhow::Result<()> {
    let Routing::Login {
        outputs,
        close,
        bound,
        pending,
    } = routing
    else {
        return Ok(());
    };
    for output in outputs {
        endpoint
            .send(frame_of(output))
            .await
            .context("send output")?;
    }
    if bound.is_some() {
        let guard = rt.world.lock().await;
        let announcements = presence_announcement(
            rt,
            guard.world(),
            session_id,
            mud_engine::presence::entered,
        );
        drop(guard);
        for output in announcements {
            endpoint
                .send(WorldFrame::Output(output))
                .await
                .context("send output")?;
        }
    }
    if close {
        endpoint
            .send(WorldFrame::Close(SessionClose { session_id }))
            .await
            .context("send close")?;
        rt.sessions.disconnect(session_id);
    }
    if let Some(effect) = pending {
        in_flight.spawn(session_id, effect, &rt.backend);
    }
    Ok(())
}

/// How many input lines a session may send while its login effect is in
/// flight; enough for a MUD client's autologin burst, small enough that a
/// flood costs nothing.
const MAX_HELD_LINES: usize = 8;

/// Login effects running off the loop, and the input each of their sessions
/// sent meanwhile. A session has an entry in `held` exactly while one of its
/// effects is in flight.
#[derive(Default)]
struct InFlight {
    tasks: JoinSet<CompletedEffect>,
    held: HashMap<SessionId, VecDeque<SessionInput>>,
}

impl InFlight {
    /// Runs `effect` for `session` in its own task against a clone of the backend.
    fn spawn(&mut self, session: SessionId, effect: PendingEffect, backend: &DbBackend) {
        self.held.entry(session).or_default();
        let backend = backend.clone();
        self.tasks.spawn(async move { effect.run(&backend).await });
    }

    /// Holds `input` back if its session is waiting on an effect, so it is
    /// handled after the result instead of being lost; returns it otherwise.
    fn hold(&mut self, input: SessionInput) -> Option<SessionInput> {
        let Some(queue) = self.held.get_mut(&input.session_id) else {
            return Some(input);
        };
        if queue.len() < MAX_HELD_LINES {
            queue.push_back(input);
        } else {
            tracing::debug!(session_id = %input.session_id, "held input over cap dropped");
        }
        None
    }

    /// Ends `session`'s wait and returns the input it sent meanwhile, in order.
    fn finish(&mut self, session: SessionId) -> VecDeque<SessionInput> {
        self.held.remove(&session).unwrap_or_default()
    }

    /// Drops a disconnected session's held input.
    fn forget(&mut self, session: SessionId) {
        self.held.remove(&session);
    }
}

/// Handles input `session` sent while it waited, in order. Stops as soon as a
/// line starts another effect; the rest wait for that one.
async fn replay(
    endpoint: &mut InMemoryEndpoint<WorldFrame, GatewayFrame>,
    rt: &mut TenantRuntime,
    in_flight: &mut InFlight,
    session: SessionId,
    mut lines: VecDeque<SessionInput>,
) -> anyhow::Result<()> {
    while let Some(input) = lines.pop_front() {
        if let Some(queue) = in_flight.held.get_mut(&session) {
            queue.push_front(input);
            // Nothing new can have arrived since `finish`: still one loop turn.
            queue.extend(lines);
            return Ok(());
        }
        handle_input(endpoint, rt, in_flight, input).await?;
    }
    Ok(())
}

/// Routes one input line: pre-login input goes through the session FSM,
/// in-world input through the command pipeline. Never holds the world lock
/// across `sessions.on_input`; it is acquired only for the in-world dispatch.
#[tracing::instrument(name = "world_input", level = "info", skip_all, fields(session_id = %input.session_id))]
async fn handle_input(
    endpoint: &mut InMemoryEndpoint<WorldFrame, GatewayFrame>,
    rt: &mut TenantRuntime,
    in_flight: &mut InFlight,
    input: SessionInput,
) -> anyhow::Result<()> {
    let session_id = input.session_id;
    match rt
        .sessions
        .on_input(session_id, input.line.as_str(), Instant::now())
    {
        login @ Routing::Login { .. } => {
            handle_routing(endpoint, rt, in_flight, session_id, login).await?;
        }
        Routing::InWorld => {
            let mut guard = rt.world.lock().await;
            let dispatched = rt.pipeline.dispatch(
                guard.world(),
                &rt.places,
                &rt.sessions.resolver(&rt.builtins),
                &input,
            );
            match dispatched {
                Ok(outcome) => {
                    for effect in outcome.effects {
                        guard.submit(MutationCommand::new(effect));
                    }
                    // Resolved before unbind below so the roster still maps
                    // this session; the quitter is excluded by entity, not
                    // by session presence.
                    let farewells = if matches!(outcome.disposition, SessionDisposition::Close) {
                        presence_announcement(
                            rt,
                            guard.world(),
                            session_id,
                            mud_engine::presence::left,
                        )
                    } else {
                        Vec::new()
                    };
                    drop(guard);
                    for output in outcome.outputs {
                        endpoint
                            .send(WorldFrame::Output(output))
                            .await
                            .context("send output")?;
                    }
                    for output in farewells {
                        endpoint
                            .send(WorldFrame::Output(output))
                            .await
                            .context("send output")?;
                    }
                    if matches!(outcome.disposition, SessionDisposition::Close) {
                        endpoint
                            .send(WorldFrame::Close(SessionClose { session_id }))
                            .await
                            .context("send close")?;
                        rt.sessions.disconnect(session_id);
                    }
                }
                Err(PipelineError::UnknownSession(session)) => {
                    drop(guard);
                    tracing::debug!(session_id = %session, "dispatch for unknown session dropped");
                }
                Err(PipelineError::CommandIdExhausted) => {
                    drop(guard);
                    anyhow::bail!("command-id space exhausted");
                }
                // INVARIANT: PipelineError is #[non_exhaustive]; treat any
                // future variant as fatal rather than silently dropping it.
                Err(error) => {
                    drop(guard);
                    return Err(anyhow::Error::from(error)).context("pipeline dispatch");
                }
            }
        }
        Routing::Unknown => tracing::debug!(%session_id, "input for unknown session dropped"),
    }
    Ok(())
}

/// The outputs announcing `session_id`'s puppet entering or leaving its
/// room. Empty when the session has no in-world binding (pre-login) or its
/// puppet has no location — both mean no room audience to tell.
///
/// Resolves the binding and the audience while the caller still holds the
/// world lock: the binding is about to be dropped (spawn's `bound` is
/// transient; quit/disconnect unbind right after), so the roster lookup
/// must happen before that unbind, not after.
fn presence_announcement(
    rt: &TenantRuntime,
    world: &World,
    session_id: SessionId,
    message: fn(Locale, &str) -> StyledText,
) -> Vec<mud_schema::SessionOutput> {
    let Some(binding) = rt.sessions.binding_of(session_id) else {
        return Vec::new();
    };
    let Some(place) = world.location_of(binding.puppet) else {
        return Vec::new();
    };
    let text = message(rt.locale.clone(), binding.name.as_str());
    mud_engine::presence::announce(
        world,
        &rt.sessions.resolver(&rt.builtins),
        place,
        binding.puppet,
        &text,
    )
}

/// Handles a gateway-reported socket drop: announces the departure to the
/// puppet's room, then unbinds the session. Order matters — the roster must
/// still hold the binding while the audience is resolved, so the
/// announcement is computed (and the world guard dropped) before
/// `sessions.disconnect` removes it.
async fn handle_disconnect(
    endpoint: &mut InMemoryEndpoint<WorldFrame, GatewayFrame>,
    rt: &mut TenantRuntime,
    session_id: SessionId,
) -> anyhow::Result<()> {
    let guard = rt.world.lock().await;
    let farewells =
        presence_announcement(rt, guard.world(), session_id, mud_engine::presence::left);
    drop(guard);
    for output in farewells {
        endpoint
            .send(WorldFrame::Output(output))
            .await
            .context("send output")?;
    }
    rt.sessions.disconnect(session_id);
    Ok(())
}

#[cfg(test)]
mod tests {
    use mud_core::{EntityId, Generation, SlotIndex, TenantTag, TickEvent};
    use tracing_test::traced_test;

    use super::{InFlight, MAX_HELD_LINES, log_tick_event};
    use mud_schema::{InputLine, SessionId, SessionInput};
    use std::num::NonZeroU64;

    fn input(line: &str) -> SessionInput {
        SessionInput {
            session_id: SessionId::new(NonZeroU64::MIN),
            line: InputLine::new(line),
        }
    }

    #[test]
    fn input_passes_through_when_no_effect_is_in_flight() {
        let mut in_flight = InFlight::default();
        assert!(in_flight.hold(input("look")).is_some());
    }

    #[test]
    fn held_input_is_kept_in_order_up_to_the_cap() {
        let mut in_flight = InFlight::default();
        let session = SessionId::new(NonZeroU64::MIN);
        in_flight.held.entry(session).or_default();
        for n in 0..MAX_HELD_LINES + 3 {
            assert!(in_flight.hold(input(&n.to_string())).is_none());
        }
        let held: Vec<String> = in_flight
            .finish(session)
            .into_iter()
            .map(|i| i.line.as_str().to_owned())
            .collect();
        let expected: Vec<String> = (0..MAX_HELD_LINES).map(|n| n.to_string()).collect();
        assert_eq!(held, expected);
        assert!(in_flight.hold(input("look")).is_some(), "finish ends the wait");
    }

    #[test]
    #[traced_test]
    fn entity_creation_logs_at_debug_not_info() {
        let entity = EntityId::new(
            TenantTag::default(),
            SlotIndex::new(1),
            Generation::new(0).expect("generation 0 is in range"),
        );
        log_tick_event(&TickEvent::Created { entity });

        logs_assert(|lines: &[&str]| {
            let created: Vec<_> = lines
                .iter()
                .filter(|line| line.contains("entity created"))
                .collect();
            match created.as_slice() {
                [line] if line.contains("DEBUG") => Ok(()),
                [line] => Err(format!("expected DEBUG, got: {line}")),
                other => Err(format!("expected exactly one line, got {}", other.len())),
            }
        });
    }
}
