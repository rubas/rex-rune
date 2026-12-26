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

/// The agent that runs in a pane, by its process. A launcher that waits for `agy` is a shell there,
/// so then by the name that `agy` reports its status under.
pub fn agent_in(model: &HostModel, block: &str) -> Option<&'static str> {
    let program = model.programs.get(block)?;
    let process = model.foreground.get(block).and_then(|chain| chain.first());
    let reports = |name: &str| {
        let records = model.activity.get(block).into_iter().flatten();
        records
            .filter(|(_, r)| r.owner.as_ref() == process)
            .any(|(_, r)| r.app.as_deref() == Some(name))
    };
    AGENTS
        .iter()
        .map(|(id, _)| *id)
        .find(|id| id == program || (*id == "agy" && reports("antigravity")))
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
