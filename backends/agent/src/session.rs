//! One WebSocket session with the bridge/agent, per the wire spec
//! (docs/agent-protocol.md). Single-threaded: the socket runs with a
//! short read timeout and mic frames are polled between reads — same
//! no-async, no-select approach as the wyoming backend.

use std::collections::VecDeque;
use std::net::TcpStream;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use quacksat_core::announce::Lang;
use quacksat_core::audio::{FRAME_SAMPLES, PIPELINE_RATE};
use quacksat_core::config::Config;
use quacksat_core::playback::Player;
use quacksat_core::robotd::Control;
use quacksat_core::thinking::ThinkingPose;
use quacksat_core::listen::{Listened, Listening};
use quacksat_core::wake::WakeDetector;
use serde_json::{Value, json};
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

use quacksat_core::tools::{self, Robot};
use quacksat_core::voice::{self, Voice};

pub struct Deps<'a> {
    pub config: &'a Config,
    pub frames: &'a mpsc::Receiver<Vec<i16>>,
    pub detector: &'a mut dyn WakeDetector,
    pub player: &'a mut Player,
    /// Every lane the tools act on: robotd, and the navigation
    /// daemon's when one answers on its socket.
    pub robot: &'a mut Robot,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mic {
    /// Wake word armed, nothing streamed.
    Idle,
    /// Forwarding mic frames to the bridge.
    Streaming,
}

/// ~320 ms of pre-roll flushed on wake, as in the wyoming backend.
const PREROLL_FRAMES: usize = 10;
const POLL: Duration = Duration::from_millis(50);
/// A `say` the bridge has not answered (no `tts.end`, no `error`) in
/// this long is given up: the duck goes back to listening for its wake
/// word, which it does not while a sentence of its own is on its way.
const SAY_TIMEOUT: Duration = Duration::from_secs(15);
// When the mic counts, how long it stays open and what closes the turn
// live in `quacksat_core::listen`, shared with the direct backend.

type Ws = WebSocket<MaybeTlsStream<TcpStream>>;

pub fn run_session(mut ws: Ws, deps: &mut Deps) -> anyhow::Result<()> {
    // Short socket timeouts turn the blocking read into a poll so mic
    // frames can be serviced in between.
    if let MaybeTlsStream::Plain(tcp) = ws.get_ref() {
        tcp.set_read_timeout(Some(POLL))?;
        tcp.set_write_timeout(Some(Duration::from_secs(5)))?;
    } else if let MaybeTlsStream::Rustls(tls) = ws.get_ref() {
        tls.get_ref().set_read_timeout(Some(POLL))?;
        tls.get_ref()
            .set_write_timeout(Some(Duration::from_secs(5)))?;
    }

    // The catalog announced here is the robot's own skill list, so the
    // lane gets its attempt to come back before it is read: a bridge
    // reconnect is the natural moment to notice robotd is up again.
    deps.robot.redial();
    send_json(
        &mut ws,
        &json!({
            "type": "session.start",
            "version": 1,
            "satellite": {"name": deps.config.agent.name, "version": env!("CARGO_PKG_VERSION")},
            "audio": {"rate": PIPELINE_RATE, "channels": 1, "format": "s16le"},
            "tools": tools::catalog(deps.robot),
        }),
    )?;

    let mut mic = Mic::Idle;
    let mut listening = Listening::new();
    let mut preroll: VecDeque<Vec<i16>> = VecDeque::with_capacity(PREROLL_FRAMES);
    let mut playing_tts = false;
    let mut listen_after_tts = false;
    let mut pose = ThinkingPose::from_config(&deps.config.thinking);
    let reply_timeout = Duration::from_secs_f32(deps.config.thinking.timeout_s);
    // The duck's own sentences (`quacksat_core::announce`) need a bridge
    // that speaks them: one that lists `say` in session.ready's
    // `features`. An older bridge never gets one.
    let mut bridge_says = false;
    let mut bridge_lang: Option<String> = None;
    let mut saying: Option<(String, Instant)> = None;
    let mut says_sent: u64 = 0;

    loop {
        // Where the turn stands follows from the session's own state,
        // read once per pass (at most 50 ms apart).
        voice::set(if playing_tts {
            Voice::Responding
        } else if mic == Mic::Streaming {
            Voice::Listening
        } else if pose.waited().is_some() {
            Voice::Processing
        } else {
            Voice::Idle
        });

        // 1. Socket first, so listen.stop / tool calls beat mic frames.
        match ws.read() {
            Ok(Message::Text(text)) => {
                let event: Value = match serde_json::from_str(&text) {
                    Ok(event) => event,
                    Err(e) => {
                        tracing::debug!(error = %e, "unparsable event skipped");
                        continue;
                    }
                };
                match event.get("type").and_then(Value::as_str).unwrap_or("") {
                    "session.ready" => {
                        let agent = event
                            .pointer("/agent/name")
                            .and_then(Value::as_str)
                            .unwrap_or("?");
                        bridge_says = event
                            .get("features")
                            .and_then(Value::as_array)
                            .is_some_and(|features| features.iter().any(|f| f == "say"));
                        bridge_lang = event
                            .get("language")
                            .and_then(Value::as_str)
                            .filter(|code| !code.is_empty())
                            .map(str::to_owned);
                        tracing::info!(agent, bridge_says, language = ?bridge_lang, "session ready");
                    }
                    "listen.start" => {
                        if playing_tts {
                            listen_after_tts = true;
                        } else if mic == Mic::Idle {
                            enter_streaming(&mut mic, &mut listening);
                            tracing::info!("listening (bridge request)");
                        }
                    }
                    "listen.stop" => {
                        if mic == Mic::Streaming {
                            stop_streaming(&mut mic, deps);
                        }
                    }
                    "tts.start" => {
                        pose.end(&mut deps.robot.lane.control);
                        let rate =
                            event.get("rate").and_then(Value::as_u64).unwrap_or(22_050) as u32;
                        let channels =
                            event.get("channels").and_then(Value::as_u64).unwrap_or(1) as u16;
                        tracing::info!(rate, channels, "tts playback starting");
                        playing_tts = true;
                        if let Err(e) = deps.player.begin_stream(rate, channels) {
                            tracing::warn!(error = %e, "speaker unavailable — tts dropped");
                        }
                    }
                    "tts.end" => {
                        // Half-duplex completion point: drain playback,
                        // discard mic backlog, forget the wake phrase.
                        deps.player.end_stream();
                        while deps.frames.try_recv().is_ok() {}
                        deps.detector.reset();
                        playing_tts = false;
                        saying = None;
                        tracing::info!("tts played");
                        if std::mem::take(&mut listen_after_tts) {
                            enter_streaming(&mut mic, &mut listening);
                            tracing::info!("listening (follow-up turn)");
                        }
                    }
                    "tool.call" => {
                        // The agent is acting: the body is its now (the
                        // clock keeps running toward the reply timeout).
                        pose.release();
                        let id = event.get("id").and_then(Value::as_str).unwrap_or("");
                        let name = event.get("name").and_then(Value::as_str).unwrap_or("");
                        let args = event.get("args").cloned().unwrap_or_else(|| json!({}));
                        tracing::info!(id, name, "tool call");
                        let reply = match tools::execute(name, &args, deps.robot) {
                            Ok(data) => {
                                json!({"type": "tool.result", "id": id, "ok": true, "data": data})
                            }
                            Err(error) => {
                                tracing::info!(id, error, "tool refused");
                                json!({"type": "tool.result", "id": id, "ok": false, "error": error})
                            }
                        };
                        send_json(&mut ws, &reply)?;
                        // robot.head / robot.look posed the head on
                        // purpose; any other tool leaves it free, so
                        // thinking may resume.
                        if !matches!(name, "robot.head" | "robot.look") {
                            pose.resume();
                        }
                    }
                    "ping" => {
                        let mut pong = event.clone();
                        pong["type"] = json!("pong");
                        send_json(&mut ws, &pong)?;
                    }
                    "error" => {
                        let message = event.get("message").and_then(Value::as_str).unwrap_or("");
                        tracing::warn!(message, "bridge error");
                        // A `say` the bridge could not speak: nothing
                        // will come, the wake word is armed again.
                        if let Some((id, _)) = &saying
                            && event.get("id").and_then(Value::as_str) == Some(id.as_str())
                        {
                            saying = None;
                        }
                        if pose.waited().is_some() {
                            pose.end(&mut deps.robot.lane.control);
                            sad_ack(deps);
                        }
                    }
                    other => tracing::debug!(event = other, "ignored event"),
                }
                continue;
            }
            // TTS audio; anything binary outside a clip is dropped.
            Ok(Message::Binary(bytes)) => {
                if playing_tts {
                    deps.player.write_stream(&bytes);
                }
                continue;
            }
            Ok(Message::Close(_)) => return Ok(()),
            Ok(_) => continue, // WS-level ping/pong, handled by tungstenite
            Err(tungstenite::Error::Io(e))
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::TimedOut => {}
            Err(tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed) => {
                return Ok(());
            }
            Err(e) => return Err(e.into()),
        }

        // Between an utterance and its reply: hold the thinking pose, and
        // give up with the sad tock if the agent never answers.
        pose.tick(&mut deps.robot.lane.control);
        if pose.waited().is_some_and(|waited| waited > reply_timeout) {
            tracing::warn!(
                timeout_s = deps.config.thinking.timeout_s,
                "no reply from the agent"
            );
            pose.end(&mut deps.robot.lane.control);
            sad_ack(deps);
        }

        // Between turns: a sentence of the duck's own (how a journey
        // ended, why it walks), handed to the bridge to speak.
        if saying.as_ref().is_some_and(|(_, at)| at.elapsed() > SAY_TIMEOUT) {
            tracing::warn!("the bridge never spoke the sentence; going on without it");
            saying = None;
        }
        if mic == Mic::Idle
            && !playing_tts
            && saying.is_none()
            && pose.waited().is_none()
            && let Some(event) = deps.robot.announcer.as_ref().and_then(|a| a.next())
        {
            let lang = Lang::resolve(deps.config, bridge_lang.as_deref());
            let text = event.phrase(lang);
            if bridge_says {
                says_sent += 1;
                let id = format!("say-{says_sent}");
                tracing::info!(id, text, "announcing");
                send_json(&mut ws, &json!({"type": "say", "id": id, "text": text, "lang": lang.code()}))?;
                saying = Some((id, Instant::now()));
            } else {
                tracing::info!(text, "not said: the bridge does not speak `say` (no such feature in session.ready)");
            }
        }

        // 2. Then the mic — draining the whole backlog: the socket poll
        // above blocks up to 50 ms while frames arrive every 32 ms, so
        // one-frame-per-iteration falls behind real time and starves the
        // wake detector with gapped audio.
        while let Ok(frame) = deps.frames.try_recv() {
            if playing_tts {
                continue; // deaf while the duck talks (ADR 0003)
            }
            match mic {
                // A sentence of the duck's own is on its way: no wake
                // until it has been said (half-duplex).
                Mic::Idle if saying.is_some() => continue,
                Mic::Idle => {
                    if deps.detector.feed(&frame) {
                        let model = match deps.config.wake.mode {
                            quacksat_core::config::WakeMode::Openwakeword => {
                                deps.config.wake.model.clone()
                            }
                            other => format!("{other:?}").to_lowercase(),
                        };
                        tracing::info!("wake");
                        if !chirp(&mut deps.robot.lane.control) {
                            wake_ack(deps);
                        }
                        let score = deps.detector.last_score();
                        send_json(
                            &mut ws,
                            &json!({"type": "wake", "model": model, "score": score}),
                        )?;
                        enter_streaming(&mut mic, &mut listening);
                        for buffered in preroll.drain(..) {
                            send_audio(&mut ws, &buffered)?;
                        }
                        send_audio(&mut ws, &frame)?;
                    } else {
                        if preroll.len() == PREROLL_FRAMES {
                            preroll.pop_front();
                        }
                        preroll.push_back(frame);
                    }
                }
                Mic::Streaming => {
                    // The local wake ack is sounding: the mic hears it
                    // (no AEC) and the VAD would take it for speech.
                    // `deafen`, not a plain skip — the program exits
                    // before the sound does, so the frames just after it
                    // go too (`listen::TAIL_FRAMES`).
                    if deps.player.is_playing() {
                        listening.deafen();
                        continue;
                    }
                    send_audio(&mut ws, &frame)?;
                    match listening.feed(&frame) {
                        Listened::Open => {}
                        Listened::Done => {
                            send_json(&mut ws, &json!({"type": "utterance.end"}))?;
                            stop_streaming(&mut mic, deps);
                            pose.begin();
                        }
                        Listened::Silent => {
                            tracing::debug!(
                                frames = listening.frames(),
                                "utterance timeout"
                            );
                            send_json(&mut ws, &json!({"type": "utterance.end"}))?;
                            stop_streaming(&mut mic, deps);
                            // A silent turn gets no answer: expecting one
                            // would end in a spurious sad tock.
                        }
                    }
                }
            }
        }
    }
}

fn enter_streaming(mic: &mut Mic, listening: &mut Listening) {
    *mic = Mic::Streaming;
    *listening = Listening::new();
}

fn stop_streaming(mic: &mut Mic, deps: &mut Deps) {
    *mic = Mic::Idle;
    // Forget the utterance so the detector cannot wake on its own tail.
    deps.detector.reset();
}

/// The wake acknowledgement is robotd's job first (ADR 0003): a chirp
/// from the duck itself, independent of the bridge round-trip. Returns
/// whether the robot actually accepted it.
fn chirp(control: &mut Option<Control>) -> bool {
    use duck_ipc_proto as proto;
    let Some(c) = control else { return false };
    let call = proto::Call::RobotSound(proto::SoundParams {
        tag: proto::SoundTag::Chirp,
        hold: None,
    });
    match c.intent(&call) {
        Ok(result) if result.accepted => true,
        Ok(result) => {
            tracing::debug!(reason = ?result.reason, "chirp refused");
            false
        }
        Err(e) => {
            tracing::warn!(error = %e, "robotd lost — continuing without it");
            *control = None;
            false
        }
    }
}

/// Local fallback wake acknowledgement, so the user hears the duck is
/// listening even when robotd cannot quack (dev machine, empty bank).
fn wake_ack(deps: &mut Deps) {
    let result = match &deps.config.audio.wake_sound {
        Some(path) => deps.player.play_wav(std::path::Path::new(path)),
        None => deps
            .player
            .play_pcm(quacksat_core::playback::wake_ack_pcm()),
    };
    if let Err(e) = result {
        tracing::debug!(error = %e, "wake ack not played");
    }
}

/// The give-up sound: robotd's low peck tock, or the local synthesized
/// sigh when the robot cannot play one.
fn sad_ack(deps: &mut Deps) {
    if quacksat_core::thinking::sad_tock(&mut deps.robot.lane.control) {
        return;
    }
    if let Err(e) = deps.player.play_pcm(quacksat_core::playback::sad_pcm()) {
        tracing::debug!(error = %e, "sad ack not played");
    }
}

fn send_json(ws: &mut Ws, event: &Value) -> anyhow::Result<()> {
    ws.send(Message::text(event.to_string()))?;
    Ok(())
}

fn send_audio(ws: &mut Ws, frame: &[i16]) -> anyhow::Result<()> {
    debug_assert!(frame.len() <= FRAME_SAMPLES);
    let bytes: Vec<u8> = frame.iter().flat_map(|s| s.to_le_bytes()).collect();
    ws.send(Message::binary(bytes))?;
    Ok(())
}
