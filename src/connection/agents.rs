//! The agents that Rex Rune knows by their process, and which of them can listen to a recording.
use super::HostModel;

/// In the order that Settings lists them.
///
/// Antigravity (`agy`, Rex 1.1.0-preview.1 or newer) and OMP read the same Agent Skills
/// directory as Pi. Rex does not yet accept an `omp` harness name, so changes for OMP
/// use Rex's Pi target to manage that shared file.
pub const AGENTS: [(&str, &str); 6] = [
    ("claude", "Claude Code"),
    ("codex", "Codex"),
    ("opencode", "OpenCode"),
    ("pi", "Pi"),
    ("agy", "Antigravity"),
    ("omp", "OMP"),
];

/// The agent that runs in front of a pane, by its process. What a status record says of its program
/// never counts: any text that a shell prints can hold one.
pub fn agent_in(model: &HostModel, block: &str) -> Option<&'static str> {
    let program = model.programs.get(block)?;
    AGENTS.iter().map(|(id, _)| *id).find(|id| id == program)
}

/// How an agent opens a sound file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ear {
    /// Astra in Codex.
    Codex,
    /// Gemini in Antigravity.
    Agy,
}

impl Ear {
    /// Where the agent's model takes sound. The model goes by its short name or its full one.
    pub fn of(program: &str, model: &str) -> Option<Self> {
        let is = |names: &[&str]| model.split('-').any(|part| names.contains(&part));
        match program {
            "codex" if is(&["astra"]) => Some(Self::Codex),
            "agy" if is(&["neon", "helium"]) => Some(Self::Agy),
            _ => None,
        }
    }

    pub fn tool(self, mime: &str) -> String {
        match self {
            Self::Codex => format!("functions.exec audio() ({mime}, base64 without whitespace)"),
            Self::Agy => "read_file, which gives you the sound as media".into(),
        }
    }
}
