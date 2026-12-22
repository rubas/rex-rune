//! A server can offer a read-only load and memory snapshot without a session.
use super::{HostModel, Shared};
use rexrs::api::client::Action;
use serde::Deserialize;
use std::time::{Duration, Instant};
use tokio::time::timeout;

pub const ACTION: &str = "server_usage";
const INTERVAL: Duration = Duration::from_secs(15);

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Usage {
    pub cpus: u32,
    pub load: f64,
    pub used: u64,
    pub total: u64,
}

impl Usage {
    pub fn current(host: &HostModel, since: Instant) -> Option<Self> {
        let (time, value) = host.server_usage?;
        (since.saturating_duration_since(time) < INTERVAL).then_some(value)
    }

    fn valid(&self) -> bool {
        self.cpus > 0
            && self.load.is_finite()
            && self.load >= 0.
            && self.total > 0
            && self.used <= self.total
    }
}

#[derive(Default)]
pub(super) struct Reader {
    asked: Option<Instant>,
}

impl Reader {
    pub(super) fn start(&mut self, host: &HostModel, epoch: u64) -> bool {
        if epoch != host.connection_epoch
            || !host.offers_lua_action(ACTION)
            || self.asked.is_some_and(|at| at.elapsed() < INTERVAL)
        {
            return false;
        }
        self.asked = Some(Instant::now());
        true
    }
}

async fn snapshot(shared: &Shared, endpoint: &str) -> anyhow::Result<Usage> {
    let mut client = super::discovery(shared, endpoint, "Rex Rune (server usage)").await?;
    let result = client
        .call(Action::new(ACTION).args(serde_json::json!({"op":"snapshot"})))
        .await?;
    let _ = timeout(Duration::from_millis(100), client.close()).await;
    Ok(serde_json::from_value(result.result.unwrap_or_default())?)
}

/// A failed sample clears old numbers. The live session count comes from the host inventory.
pub(super) async fn read(endpoint: String, shared: Shared, epoch: u64) {
    let sample = timeout(Duration::from_secs(3), snapshot(&shared, &endpoint))
        .await
        .ok()
        .and_then(Result::ok)
        .filter(Usage::valid);
    shared.update(|host| {
        if host.connection_epoch == epoch && host.connected {
            host.server_usage = sample.map(|value| (Instant::now(), value));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_usage_filters_invalid_replies_and_expires_on_a_new_hover() {
        let value = Usage {
            cpus: 8,
            load: 11.,
            used: 1,
            total: 2,
        };
        assert!(value.valid());
        assert!(!Usage { cpus: 0, ..value }.valid());
        assert!(!Usage { load: -1., ..value }.valid());
        assert!(!Usage { total: 0, ..value }.valid());
        assert!(!Usage { used: 3, ..value }.valid());
        let now = Instant::now();
        let host = HostModel {
            server_usage: Some((now, value)),
            ..Default::default()
        };
        assert!(Usage::current(&host, now).is_some());
        assert!(Usage::current(&host, now + INTERVAL).is_none());
    }
}
