//! What the person wrote on a review and hasn't sent yet.
use super::*;

/// A comment on one change of a review, kept until an answer takes it along or its question is
/// gone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewComment {
    /// The saved host's endpoint.
    pub endpoint: String,
    /// The pane that asked.
    pub block: String,
    /// The review's file on that host.
    pub review: String,
    /// The change by its title, which is its own within a review.
    pub change: String,
    pub text: String,
}

pub(super) fn comment_identity(comment: &Value) -> Option<Value> {
    let field = |name| comment.get(name).filter(|v| v.is_string()).cloned();
    Some(Value::Array(vec![
        field("endpoint")?,
        field("block")?,
        field("review")?,
        field("change")?,
    ]))
}
