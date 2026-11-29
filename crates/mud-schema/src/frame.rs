//! The M1 IPC frame vocabulary (§2.1.3, §2.7 step 2).
//!
//! Frames are split by direction so an illegal direction is unrepresentable:
//! the Gateway can only construct a [`GatewayFrame`], the World only a
//! [`WorldFrame`]. The transport (M1-11) length-prefixes and multiplexes these;
//! it never reinterprets a frame as the other direction.

use serde::{Deserialize, Serialize};

use mud_core::StyledText;

use crate::session::{PeerAddr, SchemaVersion, SessionId, WorldId};

/// A single line of raw player input, as decoded from telnet/IAC by the Gateway
/// (§2.7 step 2).
///
/// A marker newtype: no invariant is enforced here. Content limits and
/// control-char/ANSI stripping (§3.6.4) are command-scoped (`say`/`emote`) and
/// applied downstream in the command pipeline (M1-17), so the IPC boundary
/// carries the line verbatim and must not re-validate it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[must_use]
pub struct InputLine(String);

impl InputLine {
    /// Wraps a decoded line of player input.
    pub fn new(line: impl Into<String>) -> Self {
        Self(line.into())
    }

    /// Returns the input line.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Styled text rendered by World presentation to one client.
///
/// Carries transport-neutral styled-text model (§3.20.1.1) across IPC
/// boundary; ANSI escape generation happens only in Gateway's per-session
/// telnet renderer (§3.20.1.2, wired in M1-26).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[must_use]
pub struct OutputText(StyledText);

impl OutputText {
    /// Wraps styled output text. Plain strings convert via `StyledText`'s
    /// `From<&str>`/`From<String>` impls.
    pub fn new(text: impl Into<StyledText>) -> Self {
        Self(text.into())
    }

    /// Returns the underlying styled text.
    pub fn styled(&self) -> &StyledText {
        &self.0
    }

    /// The concatenated text with all styling dropped — the plain-text
    /// projection used where only the characters matter.
    #[must_use]
    pub fn to_plain_string(&self) -> String {
        self.0.to_plain_string()
    }
}

/// A line of player input forwarded from Gateway to World (§2.7 step 2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[must_use]
pub struct SessionInput {
    /// The session the input belongs to.
    pub session_id: SessionId,
    /// The decoded input line, stripped of telnet/IAC framing by the Gateway.
    pub line: InputLine,
}

/// How the Gateway terminates an output block (§2.8.2 line discipline).
///
/// A [`Line`](OutputKind::Line) is a completed message: the Gateway ends the
/// line after it. A [`Prompt`](OutputKind::Prompt) awaits input on the same
/// line: the Gateway leaves it unterminated and the EOR/GA prompt frame tells
/// prompt-aware clients where the prompt ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[must_use]
pub enum OutputKind {
    /// A completed message; the Gateway terminates it with a line ending.
    Line,
    /// An input prompt; left unterminated so the cursor rests on the line.
    Prompt,
}

/// Rendered output destined for one client session.
///
/// Carries [`OutputText`], styled text crossing the IPC boundary
/// version-locked at build time (§2.8.5.7): Gateway and World rebuild
/// together, so the World renders no ANSI itself — that happens only in
/// Gateway's per-session telnet renderer (§3.20.1.2, M1-26).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[must_use]
pub struct SessionOutput {
    /// The session the output is destined for.
    pub session_id: SessionId,
    /// The text to present to the client.
    pub text: OutputText,
    /// How the Gateway terminates the block (§2.8.2 line discipline).
    pub kind: OutputKind,
}

/// Announces that a client has connected and a new session exists.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[must_use]
pub struct SessionConnect {
    /// The newly minted session.
    pub session_id: SessionId,
    /// Where the client connected from (§3.15.1.2 per-source login limit).
    pub source: PeerAddr,
}

/// Announces that a client connection has dropped (Gateway → World).
///
/// A structured reason (graceful vs. linkdead, §3.15.2) is deferred to M7-grade
/// linkdead handling; M1 needs only clean connect and quit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[must_use]
pub struct SessionDisconnect {
    /// The session that dropped.
    pub session_id: SessionId,
}

/// Instructs the Gateway to close a session's connection (World → Gateway;
/// World-initiated close, e.g. `quit` or a kick).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[must_use]
pub struct SessionClose {
    /// The session to close.
    pub session_id: SessionId,
}

/// The resume handshake a Gateway sends to (re-)announce a World the set of live
/// sessions it is holding (§2.1.3.2).
///
/// Sent once when an IPC channel is established — including after a World restart,
/// so a freshly started World learns the sessions already connected through the
/// Gateway. Carries the `world_id` the channel addresses and the build's
/// [`SchemaVersion`](crate::SchemaVersion) so both sides confirm they speak the
/// same version-locked schema (§2.8.5.7) before any gameplay frame flows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[must_use]
pub struct ResumeHandshake {
    /// The World this channel addresses.
    pub world_id: WorldId,
    /// The frame-schema version the Gateway was built against.
    pub schema_version: SchemaVersion,
    /// The sessions the Gateway currently holds for this World.
    pub live_sessions: Vec<SessionId>,
}

/// The World's acknowledgement of a [`ResumeHandshake`], confirming both sides
/// agree on the World and the schema version (§2.1.3.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[must_use]
pub struct HandshakeAck {
    /// The World confirming it is the addressed World.
    pub world_id: WorldId,
    /// The frame-schema version the World was built against.
    pub schema_version: SchemaVersion,
}

/// Whether a session's client should locally echo input (RFC 857 masking).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[must_use]
pub enum EchoMode {
    /// Normal input: the client echoes what the player types.
    Enabled,
    /// Secret entry (a password): the client must not echo.
    Suppressed,
}

/// Instructs the Gateway to change a session's local-echo mode
/// (World → Gateway; emitted around password entry).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[must_use]
pub struct SessionEcho {
    /// The session whose echo mode changes.
    pub session_id: SessionId,
    /// The new echo mode.
    pub mode: EchoMode,
}

/// A frame sent from Gateway to World (§2.1.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
#[must_use]
pub enum GatewayFrame {
    /// A client connected; a new session exists.
    Connect(SessionConnect),
    /// A line of player input.
    Input(SessionInput),
    /// A client connection dropped.
    Disconnect(SessionDisconnect),
    /// The channel-establishing resume handshake (§2.1.3.2).
    Resume(ResumeHandshake),
}

/// A frame sent from World to Gateway (§2.1.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
#[must_use]
pub enum WorldFrame {
    /// Rendered output for a session.
    Output(SessionOutput),
    /// A World-initiated request to close a session's connection.
    Close(SessionClose),
    /// Acknowledgement of a [`ResumeHandshake`] (§2.1.3.2).
    ResumeAck(HandshakeAck),
    /// A change to a session's local-echo mode (password masking, §2.8.2).
    Echo(SessionEcho),
}

#[cfg(test)]
mod tests {
    use std::net::{Ipv4Addr, Ipv6Addr};
    use std::num::NonZeroU64;

    use super::*;
    use crate::codec::{decode, encode};

    fn session(value: u64) -> SessionId {
        SessionId::new(NonZeroU64::new(value).expect("test session id must be non-zero"))
    }

    fn world(value: u64) -> WorldId {
        WorldId::new(NonZeroU64::new(value).expect("test world id must be non-zero"))
    }

    #[test]
    fn gateway_connect_round_trips() {
        let frame = GatewayFrame::Connect(SessionConnect {
            session_id: session(1),
            source: PeerAddr::new(Ipv6Addr::LOCALHOST.into()),
        });
        let bytes = encode(&frame).expect("encode");
        assert_eq!(decode::<GatewayFrame>(&bytes).expect("decode"), frame);
    }

    #[test]
    fn gateway_input_round_trips() {
        let frame = GatewayFrame::Input(SessionInput {
            session_id: session(2),
            line: InputLine::new("look"),
        });
        let bytes = encode(&frame).expect("encode");
        assert_eq!(decode::<GatewayFrame>(&bytes).expect("decode"), frame);
    }

    #[test]
    fn gateway_disconnect_round_trips() {
        let frame = GatewayFrame::Disconnect(SessionDisconnect {
            session_id: session(3),
        });
        let bytes = encode(&frame).expect("encode");
        assert_eq!(decode::<GatewayFrame>(&bytes).expect("decode"), frame);
    }

    #[test]
    fn world_output_round_trips_a_styled_payload() {
        let styled = mud_core::StyledText::new().role("Alice", mud_core::RoleName::SAY);
        let frame = WorldFrame::Output(SessionOutput {
            session_id: session(9),
            text: OutputText::new(styled),
            kind: OutputKind::Line,
        });
        let bytes = encode(&frame).expect("encode");
        assert_eq!(decode::<WorldFrame>(&bytes).expect("decode"), frame);
    }

    #[test]
    fn world_output_round_trips() {
        let frame = WorldFrame::Output(SessionOutput {
            session_id: session(4),
            text: OutputText::new("You see a room."),
            kind: OutputKind::Line,
        });
        let bytes = encode(&frame).expect("encode");
        assert_eq!(decode::<WorldFrame>(&bytes).expect("decode"), frame);
    }

    #[test]
    fn world_output_round_trips_a_prompt_block() {
        let frame = WorldFrame::Output(SessionOutput {
            session_id: session(4),
            text: OutputText::new("Password:"),
            kind: OutputKind::Prompt,
        });
        let bytes = encode(&frame).expect("encode");
        assert_eq!(decode::<WorldFrame>(&bytes).expect("decode"), frame);
    }

    #[test]
    fn world_close_round_trips() {
        let frame = WorldFrame::Close(SessionClose {
            session_id: session(5),
        });
        let bytes = encode(&frame).expect("encode");
        assert_eq!(decode::<WorldFrame>(&bytes).expect("decode"), frame);
    }

    #[test]
    fn gateway_resume_round_trips() {
        let frame = GatewayFrame::Resume(ResumeHandshake {
            world_id: world(7),
            schema_version: crate::SCHEMA_VERSION,
            live_sessions: vec![session(1), session(2), session(3)],
        });
        let bytes = encode(&frame).expect("encode");
        assert_eq!(decode::<GatewayFrame>(&bytes).expect("decode"), frame);
    }

    #[test]
    fn world_resume_ack_round_trips() {
        let frame = WorldFrame::ResumeAck(HandshakeAck {
            world_id: world(7),
            schema_version: crate::SCHEMA_VERSION,
        });
        let bytes = encode(&frame).expect("encode");
        assert_eq!(decode::<WorldFrame>(&bytes).expect("decode"), frame);
    }

    // Pins the postcard encoding of a representative frame so an accidental field
    // reorder or variant-order change is caught loudly. postcard encodes the enum
    // variant index as a varint, then the struct fields in declaration order:
    // GatewayFrame::Input = index 1; session_id = NonZeroU64 varint 2; line =
    // length-prefixed "hi" (len 2, bytes 0x68 0x69). The `InputLine` newtype is
    // serde-transparent, so wrapping the string does not change the bytes. Appending
    // the `Resume` variant must not perturb this — `Input` keeps index 1.
    #[test]
    fn input_frame_has_a_stable_encoding() {
        let frame = GatewayFrame::Input(SessionInput {
            session_id: session(2),
            line: InputLine::new("hi"),
        });
        let bytes = encode(&frame).expect("encode");
        assert_eq!(bytes, vec![0x01, 0x02, 0x02, 0x68, 0x69]);
    }

    // Connect = variant 0; session_id = 1; source = IpAddr::V4 (variant 0)
    // followed by its four octets.
    #[test]
    fn connect_frame_has_a_stable_encoding() {
        let frame = GatewayFrame::Connect(SessionConnect {
            session_id: session(1),
            source: PeerAddr::new(Ipv4Addr::LOCALHOST.into()),
        });
        assert_eq!(
            encode(&frame).expect("encode"),
            vec![0x00, 0x01, 0x00, 127, 0, 0, 1]
        );
    }

    // Disconnect = variant 2; session_id = 3.
    #[test]
    fn disconnect_frame_has_a_stable_encoding() {
        let frame = GatewayFrame::Disconnect(SessionDisconnect {
            session_id: session(3),
        });
        assert_eq!(encode(&frame).expect("encode"), vec![0x02, 0x03]);
    }

    // Resume = variant 3; world_id = 7; schema_version = 4; live_sessions =
    // [1, 2] (len 2 then the two ids). Pins the multi-field, vec-bearing frame.
    #[test]
    fn resume_frame_has_a_stable_encoding() {
        let frame = GatewayFrame::Resume(ResumeHandshake {
            world_id: world(7),
            schema_version: crate::SCHEMA_VERSION,
            live_sessions: vec![session(1), session(2)],
        });
        assert_eq!(
            encode(&frame).expect("encode"),
            vec![0x03, 0x07, 0x04, 0x02, 0x01, 0x02]
        );
    }

    // Output = variant 0; session_id = 4; text = StyledText with one plain span:
    // spans len 1, span.text "hi" (len 2, 0x68 0x69), span.style = SpanStyle::Plain
    // (variant 0); kind = OutputKind::Line (variant 0).
    #[test]
    fn output_frame_has_a_stable_encoding() {
        let frame = WorldFrame::Output(SessionOutput {
            session_id: session(4),
            text: OutputText::new("hi"),
            kind: OutputKind::Line,
        });
        assert_eq!(
            encode(&frame).expect("encode"),
            vec![0x00, 0x04, 0x01, 0x02, 0x68, 0x69, 0x00, 0x00]
        );
    }

    // Close = variant 1; session_id = 5.
    #[test]
    fn close_frame_has_a_stable_encoding() {
        let frame = WorldFrame::Close(SessionClose {
            session_id: session(5),
        });
        assert_eq!(encode(&frame).expect("encode"), vec![0x01, 0x05]);
    }

    // ResumeAck = variant 2; world_id = 7; schema_version = 4.
    #[test]
    fn resume_ack_frame_has_a_stable_encoding() {
        let frame = WorldFrame::ResumeAck(HandshakeAck {
            world_id: world(7),
            schema_version: crate::SCHEMA_VERSION,
        });
        assert_eq!(encode(&frame).expect("encode"), vec![0x02, 0x07, 0x04]);
    }

    #[test]
    fn resume_handshake_round_trips_with_no_live_sessions() {
        let frame = GatewayFrame::Resume(ResumeHandshake {
            world_id: world(7),
            schema_version: crate::SCHEMA_VERSION,
            live_sessions: vec![],
        });
        let bytes = encode(&frame).expect("encode");
        assert_eq!(decode::<GatewayFrame>(&bytes).expect("decode"), frame);
    }

    #[test]
    fn resume_handshake_round_trips_with_many_live_sessions() {
        let frame = GatewayFrame::Resume(ResumeHandshake {
            world_id: world(7),
            schema_version: crate::SCHEMA_VERSION,
            live_sessions: (1..=1000).map(session).collect(),
        });
        let bytes = encode(&frame).expect("encode");
        assert_eq!(decode::<GatewayFrame>(&bytes).expect("decode"), frame);
    }

    #[test]
    fn input_line_round_trips_telnet_iac_and_ansi_bytes_verbatim() {
        // The IPC boundary carries the line verbatim (M1-17 strips downstream), so
        // an IAC byte (0xFF) and an ANSI escape must survive encode/decode intact.
        let frame = GatewayFrame::Input(SessionInput {
            session_id: session(1),
            line: InputLine::new("hi\u{ff}\u{1b}[31m"),
        });
        let bytes = encode(&frame).expect("encode");
        assert_eq!(decode::<GatewayFrame>(&bytes).expect("decode"), frame);
    }

    #[test]
    fn output_text_round_trips_multibyte_unicode() {
        let frame = WorldFrame::Output(SessionOutput {
            session_id: session(1),
            text: OutputText::new("こんにちは 👋"),
            kind: OutputKind::Line,
        });
        let bytes = encode(&frame).expect("encode");
        assert_eq!(decode::<WorldFrame>(&bytes).expect("decode"), frame);
    }

    #[test]
    fn echo_frame_round_trips() {
        let frame = WorldFrame::Echo(SessionEcho {
            session_id: SessionId::new(NonZeroU64::new(7).expect("nonzero id")),
            mode: EchoMode::Suppressed,
        });
        let bytes = encode(&frame).expect("echo frame must encode");
        let decoded: WorldFrame = decode(&bytes).expect("echo frame must decode");
        assert_eq!(decoded, frame);
    }
}
