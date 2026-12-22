//! Max width: how many columns a wide pane takes.
use super::*;

/// The least, most and step of [`TerminalConfig::max_columns`], and the starting value when
/// turned on from Off.
pub const MAX_COLUMNS: (u16, u16, u16) = (40, 240, 4);
pub const DEFAULT_MAX_COLUMNS: u16 = 100;

impl TerminalConfig {
    /// The column cap within its range, or None when uncapped (including 0 in a hand-edited file).
    pub fn max_columns(&self) -> Option<u16> {
        self.max_columns
            .filter(|&cols| cols > 0)
            .map(|cols| cols.clamp(MAX_COLUMNS.0, MAX_COLUMNS.1))
    }

    /// One step of the Max width control: Off -> 100 on +, 40 -> Off on -, else steps of 4.
    pub fn step_max_columns(&mut self, direction: i16) {
        let dir = direction.signum();
        if dir == 0 {
            return;
        }
        self.max_columns = match self.max_columns() {
            None if dir > 0 => Some(DEFAULT_MAX_COLUMNS),
            None => None,
            Some(cols) if dir < 0 && cols <= MAX_COLUMNS.0 => None,
            Some(cols) if dir < 0 => Some(cols.saturating_sub(MAX_COLUMNS.2).max(MAX_COLUMNS.0)),
            Some(cols) => Some(cols.saturating_add(MAX_COLUMNS.2).min(MAX_COLUMNS.1)),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;

    #[test]
    fn max_columns_defaults_clamps_steps_and_omits_when_off() {
        let mut settings = Settings::default();
        assert_eq!(settings.terminal.max_columns(), None);
        let encoded = serde_json::to_value(&settings).unwrap();
        assert!(encoded["terminal"].get("max_columns").is_none());

        // Stepping up from Off jumps to the start width, then steps by 4 and clamps at 240.
        settings.terminal.step_max_columns(1);
        assert_eq!(settings.terminal.max_columns(), Some(DEFAULT_MAX_COLUMNS));
        settings.terminal.step_max_columns(1);
        assert_eq!(settings.terminal.max_columns(), Some(104));
        settings.terminal.step_max_columns(-1);
        assert_eq!(settings.terminal.max_columns(), Some(100));
        for _ in 0..20 {
            settings.terminal.step_max_columns(-1);
        }
        assert_eq!(settings.terminal.max_columns(), None);
        settings.terminal.step_max_columns(-1);
        assert_eq!(settings.terminal.max_columns(), None);

        // Hand-edited 0 reads as Off; out-of-range values clamp within 40..=240.
        for (raw, want) in [(0, None), (10, Some(40)), (84, Some(84)), (500, Some(240))] {
            let loaded: Settings =
                serde_json::from_str(&format!(r#"{{"terminal": {{"max_columns": {raw}}}}}"#))
                    .unwrap();
            assert_eq!(loaded.terminal.max_columns(), want);
        }
    }
}
