//! What someone does in the app, sent to an OpenTelemetry collector of their own: which action,
//! by key or pointer, and how long. Never a name, a path or a text of a program or a person.
//!
//! Off unless `usage.json` beside the settings names the collector. A thread of its own posts the
//! events as OTLP logs, so nothing in the app waits for it.
use flume::RecvTimeoutError;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    fmt::Debug,
    path::Path,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// Events of this long go out together.
const GATHER: Duration = Duration::from_secs(1);
const TIMEOUT: Duration = Duration::from_secs(5);
/// How long after a failure it tries again.
const RETRY: Duration = Duration::from_secs(30);
/// How many events wait at most while the collector doesn't answer.
const KEPT: usize = 5000;

#[derive(Deserialize)]
struct Config {
    /// The base address, such as `http://127.0.0.1:4318`.
    endpoint: String,
}

pub struct Event {
    pub at: SystemTime,
    pub name: &'static str,
    pub fields: Vec<(&'static str, Value)>,
}

#[derive(Default)]
pub struct UsageLog {
    events: Option<flume::Sender<Event>>,
    focused: Option<Instant>,
    /// While an action runs: what it sets off isn't an action of his.
    pub quiet: bool,
}

impl UsageLog {
    /// Reads `usage.json` beside this settings file.
    pub fn start(settings: &Path) -> Self {
        let path = settings.with_file_name("usage.json");
        let Ok(text) = std::fs::read(&path) else {
            return Self::default();
        };
        let url = serde_json::from_slice::<Config>(&text)
            .map_err(|error| error.to_string())
            .and_then(|config| logs_url(&config.endpoint));
        match url {
            Ok(url) => {
                let (events, waiting) = flume::unbounded();
                std::thread::spawn(move || post(&url, &waiting));
                Self::to(events)
            }
            Err(error) => {
                eprintln!("{} is ignored: {error}", path.display());
                Self::default()
            }
        }
    }

    pub fn to(events: flume::Sender<Event>) -> Self {
        Self {
            events: Some(events),
            ..Self::default()
        }
    }

    pub fn is_on(&self) -> bool {
        self.events.is_some()
    }

    pub fn note<const N: usize>(&self, name: &'static str, fields: [(&'static str, Value); N]) {
        if let Some(events) = &self.events {
            let _ = events.send(Event {
                at: SystemTime::now(),
                name,
                fields: fields.into(),
            });
        }
    }

    pub fn action(&self, action: &str, how: &str) {
        if self.is_on() && !self.quiet {
            self.note(
                "rex_rune.action",
                [("action", action.into()), ("how", how.into())],
            );
        }
    }

    /// Notes how long the window had the keyboard, once it hasn't anymore.
    pub fn focus(&mut self, focused: bool) {
        if focused {
            self.focused.get_or_insert_with(Instant::now);
        } else if let Some(since) = self.focused.take() {
            self.note("rex_rune.focus", [("duration_ms", millis(since))]);
        }
    }
}

pub fn millis(since: Instant) -> Value {
    u64::try_from(since.elapsed().as_millis())
        .unwrap_or(u64::MAX)
        .into()
}

/// The variant of a value alone, without what it holds.
pub fn variant(value: &impl Debug) -> String {
    let mut name = format!("{value:?}");
    let end = name.find(|c: char| !c.is_alphanumeric());
    name.truncate(end.unwrap_or(name.len()));
    name
}

/// Only this computer is reached without TLS.
fn logs_url(endpoint: &str) -> Result<String, String> {
    let url = url::Url::parse(endpoint).map_err(|error| error.to_string())?;
    let safe = match url.scheme() {
        "https" => true,
        "http" => crate::update::is_loopback_host(url.host_str()),
        _ => false,
    };
    if !safe {
        return Err("the endpoint must be https, or http on this computer".into());
    }
    Ok(format!("{}/v1/logs", endpoint.trim_end_matches('/')))
}

fn post(url: &str, events: &flume::Receiver<Event>) {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        .max_redirects(0)
        // One from the environment would carry plain http off this computer.
        .proxy(None)
        .user_agent("rex-rune")
        .build()
        .into();
    let run = format!("{:x}-{:x}", nanos(SystemTime::now()), std::process::id());
    let mut waiting = Vec::new();
    loop {
        let event = if waiting.is_empty() {
            events.recv().map_err(|_| RecvTimeoutError::Disconnected)
        } else {
            events.recv_timeout(RETRY)
        };
        match event {
            Ok(event) => waiting.push(event),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        std::thread::sleep(GATHER);
        waiting.extend(events.drain());
        waiting.drain(..waiting.len().saturating_sub(KEPT));
        let sent = agent
            .post(url)
            .content_type("application/json")
            .send(request(&run, &waiting).to_string());
        if sent.is_ok_and(|answer| answer.status().is_success()) {
            waiting.clear();
        }
    }
}

fn nanos(at: SystemTime) -> u128 {
    at.duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos()
}

/// An OTLP export request, in the JSON of the protocol.
fn request(run: &str, events: &[Event]) -> Value {
    let records: Vec<Value> = events
        .iter()
        .map(|event| {
            let own = [("event.name", event.name.into()), ("session.id", run.into())];
            let fields = own.iter().chain(&event.fields);
            json!({
                "timeUnixNano": nanos(event.at).to_string(),
                "body": { "stringValue": event.name },
                "attributes": fields.filter(|(_, value)| !value.is_null()).map(attribute).collect::<Vec<_>>(),
            })
        })
        .collect();
    let service = [
        ("service.name", "rex-rune".into()),
        ("service.version", env!("CARGO_PKG_VERSION").into()),
    ];
    json!({ "resourceLogs": [{
        "resource": { "attributes": service.iter().map(attribute).collect::<Vec<_>>() },
        "scopeLogs": [{ "logRecords": records }],
    }] })
}

fn attribute((key, value): &(&'static str, Value)) -> Value {
    let value = match value {
        Value::Bool(on) => json!({ "boolValue": on }),
        // The protocol writes a 64-bit number as a string.
        Value::Number(n) => json!({ "intValue": n.to_string() }),
        Value::String(text) => json!({ "stringValue": text }),
        other => json!({ "stringValue": other.to_string() }),
    };
    json!({ "key": key, "value": value })
}

#[cfg(test)]
#[path = "usage_log_tests.rs"]
mod tests;
