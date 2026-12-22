//! Marks this client keeps on tabs: mutes, highlights and snoozes.
use super::*;

/// A tab this client mutes, highlights or snoozes. The server never sees these marks.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarkedTab {
    /// The saved host's endpoint.
    pub endpoint: String,
    pub session: String,
    /// The Rex window id, unique on its server.
    pub window: String,
}

/// A quiet tab set aside until new activity or, optionally, a deadline.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnoozedTab {
    #[serde(flatten)]
    pub tab: MarkedTab,
    /// A wall clock time so the snooze survives sleep and a restart. Write null for
    /// activity so that choosing it in another window also replaces a timer on disk.
    pub until: Option<std::time::SystemTime>,
}

pub(super) fn marked_identity(tab: &Value) -> Option<Value> {
    let field = |name| tab.get(name).filter(|v| v.is_string()).cloned();
    Some(Value::Array(vec![field("endpoint")?, field("window")?]))
}
