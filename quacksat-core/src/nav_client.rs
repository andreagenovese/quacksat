//! A client of `quack-navd`, the daemon that owns the map, the places
//! and everything that drives the body somewhere. The name is the
//! whole point: none of that is in here, only the wire that reaches
//! it.
//!
//! The satellite is a voice satellite (the user's, 2026-09-22: quacksat
//! stays the assistant, the navigation is its own repo). It does not
//! link the navigation in: it asks, at startup, whether a daemon is
//! listening on the configured socket. If one answers, its tools are
//! announced beside the satellite's own and executed there; if none
//! does, the duck simply cannot be told to go anywhere, and says so.
//!
//! The wire is robotd's: NDJSON, JSON-RPC 2.0, one connection per lane.

use std::time::Duration;

use quack_nav_client::{Client, Error};
use serde_json::{Value, json};

use crate::config::NavConfig;

/// How long a navigation call may take before the lane gives up. A
/// journey does not block here — `robot.go_to` starts a background job
/// and answers at once — so this is the daemon's own answering time.
const CALL_TIMEOUT: Duration = Duration::from_secs(10);

/// A question the navigation asks the person: "what is this place?".
/// The daemon raises it while mapping; the satellite speaks it. Carried
/// here so the backends can hold one before the lane exposes it.
#[derive(Debug, Clone)]
pub struct Question {
    pub phrase: String,
    pub pose: Option<(f64, f64, f64)>,
}

pub struct NavLane {
    socket: String,
    /// The connection, opened on first use and again after the daemon
    /// went away (it may be restarted under the satellite).
    client: Option<Client>,
    /// The names the daemon answered with at startup.
    tools: Vec<Value>,
}

impl NavLane {
    /// Say hello and ask for the catalog. `None` when nothing answers —
    /// which is not an error: a satellite without navigation is a
    /// satellite. The daemon's protocol version is logged, and a skew
    /// with this build's is said, never a reason to stop.
    pub fn probe(config: &NavConfig) -> Option<Self> {
        if !config.enabled {
            return None;
        }
        let mut lane = NavLane::unprobed(&config.socket);
        let hello = lane.with_client(|c| c.hello("quacksat"));
        match &hello {
            Ok(h) => match quack_nav_client::proto::skew(quack_nav_client::API_VERSION, h.api_version) {
                Some(skew) => tracing::info!(socket = %config.socket, daemon = %h.daemon_version, skew, "the navigation daemon said hello"),
                None => tracing::info!(socket = %config.socket, daemon = %h.daemon_version, api_version = h.api_version, "the navigation daemon said hello"),
            },
            Err(e) => {
                tracing::info!(socket = %config.socket, reason = %e, "no navigation daemon — the duck stays put");
                return None;
            }
        }
        match lane.with_client(|c| c.catalog()) {
            Ok(tools) => {
                tracing::info!(socket = %config.socket, tools = tools.len(), "the navigation daemon answered");
                lane.tools = tools;
                Some(lane)
            }
            Err(e) => {
                tracing::warn!(socket = %config.socket, error = %e, "the navigation socket answered something else");
                None
            }
        }
    }

    /// A lane to the socket without asking anything first: the
    /// announcer's own, which keeps asking whether the daemon is there
    /// (it may start after the satellite, or restart under it).
    pub fn unprobed(socket: &str) -> Self {
        NavLane { socket: socket.to_owned(), client: None, tools: Vec::new() }
    }

    /// The daemon's catalog, as announced at startup.
    pub fn catalog(&self) -> Vec<Value> {
        self.tools.clone()
    }

    /// Whether the daemon announced this tool.
    pub fn handles(&self, name: &str) -> bool {
        self.tools.iter().any(|t| t.get("name").and_then(Value::as_str) == Some(name))
    }

    /// The explorer's pending question, if it has one. Polled by the
    /// satellite between utterances: the daemon raises the question
    /// while it maps, and only the satellite can speak it.
    pub fn take_question(&mut self) -> Option<Question> {
        let answer = self.with_client(|c| c.call("nav.take_question", json!({}))).ok()?;
        if answer.get("asking").and_then(Value::as_bool) != Some(true) {
            return None;
        }
        let pose = answer.get("pose").map(|p| {
            (
                p.get("x").and_then(Value::as_f64).unwrap_or_default(),
                p.get("y").and_then(Value::as_f64).unwrap_or_default(),
                p.get("yaw").and_then(Value::as_f64).unwrap_or_default(),
            )
        });
        Some(Question {
            phrase: answer.get("phrase").and_then(Value::as_str).unwrap_or_default().to_owned(),
            pose,
        })
    }

    /// Execute one of the daemon's tools.
    pub fn call(&mut self, name: &str, args: &Value) -> Result<Value, String> {
        self.with_client(|c| c.call(name, args.clone())).map_err(|e| match e {
            Error::Daemon { message, .. } => message,
            other => format!("the navigation daemon: {other}"),
        })
    }

    /// One exchange on the connection, opened on demand; once more on a
    /// fresh connection when the old one broke (the daemon restarted).
    fn with_client<T>(&mut self, mut f: impl FnMut(&mut Client) -> Result<T, Error>) -> Result<T, Error> {
        for attempt in 0..2 {
            if self.client.is_none() {
                self.client = Some(Client::connect_with(&self.socket, CALL_TIMEOUT)?);
            }
            match f(self.client.as_mut().expect("just connected")) {
                Err(Error::Io(e)) if attempt == 0 => {
                    self.client = None;
                    tracing::debug!(error = %e, "the navigation lane dropped; reconnecting");
                }
                other => return other,
            }
        }
        unreachable!("the loop returns on both arms")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixListener;

    /// A quack-navd that answers the hello, the catalog, one tool and a
    /// pending question, and closes each connection after `per_conn`
    /// answers — the daemon restarting under the satellite.
    fn fake(dir: &tempfile::TempDir, per_conn: usize) -> String {
        let path = dir.path().join("nav.sock");
        let listener = UnixListener::bind(&path).unwrap();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut out = stream.try_clone().unwrap();
                for line in BufReader::new(stream).lines().map_while(Result::ok).take(per_conn) {
                    let r: Value = serde_json::from_str(&line).unwrap();
                    let id = r["id"].clone();
                    let result = match (r["method"].as_str().unwrap(), r["params"]["name"].as_str()) {
                        ("nav.hello", _) => json!({"api_version": 5, "daemon_version": "test", "revision": null, "methods": [], "events": []}),
                        ("nav.catalog", _) => json!([{"name": "robot.go_to"}, {"name": "nav.take_question"}]),
                        ("nav.call", Some("nav.take_question")) => json!({"asking": true, "phrase": "Where are we?", "pose": {"x": 1.0, "y": 2.0, "yaw": 0.5}}),
                        ("nav.call", Some("robot.go_to")) => {
                            writeln!(out, "{}", json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32000, "message": "no place `moon`"}})).unwrap();
                            continue;
                        }
                        _ => json!({"ok": true}),
                    };
                    writeln!(out, "{}", json!({"jsonrpc": "2.0", "id": id, "result": result})).unwrap();
                }
            }
        });
        path.to_str().unwrap().to_owned()
    }

    #[test]
    fn the_lane_says_hello_reads_the_catalog_calls_and_survives_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        // Two answers a connection: the hello and the catalog on the first,
        // every later exchange on a connection the lane must open again.
        let socket = fake(&dir, 2);
        let mut lane = NavLane::probe(&NavConfig { enabled: true, socket }).expect("the daemon answers");
        assert!(lane.handles("robot.go_to") && !lane.handles("robot.fly"));
        assert_eq!(lane.call("robot.map_status", &json!({})).unwrap()["ok"], true);
        let q = lane.take_question().expect("a question");
        assert_eq!((q.phrase.as_str(), q.pose), ("Where are we?", Some((1.0, 2.0, 0.5))));
        assert_eq!(lane.call("robot.go_to", &json!({"place": "moon"})).unwrap_err(), "no place `moon`");
    }

    #[test]
    fn no_daemon_is_no_navigation() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("none.sock").to_str().unwrap().to_owned();
        assert!(NavLane::probe(&NavConfig { enabled: true, socket }).is_none());
        assert!(NavLane::probe(&NavConfig { enabled: false, socket: "/x".into() }).is_none());
    }
}
