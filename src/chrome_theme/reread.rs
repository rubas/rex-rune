//! Theme files read again while the window runs.
use super::*;

impl ThemeLibrary {
    /// Read the imported themes among `ids` from their files again. A file that can't be
    /// read or parsed, such as one still being written, keeps the theme it gave last.
    pub fn reread(&mut self, dir: &Path, ghostty: &ThemeDirs, ids: &[&ChromeTheme]) {
        for (index, &id) in ids.iter().enumerate() {
            if ids[..index].contains(&id) {
                continue;
            }
            let imported = if let Some(stem) = id.id().strip_prefix("custom:") {
                custom::scan(dir, Some(stem)).next().map(|(_, theme)| theme)
            } else if let Some(name) = id.id().strip_prefix("ghostty:") {
                ghostty
                    .load(name)
                    .ok()
                    .map(|term| ghostty_theme(name, term))
            } else {
                None
            };
            let Some(theme) = imported else {
                continue;
            };
            match self.0.iter_mut().find(|(existing, _)| existing == id) {
                Some((_, existing)) => *existing = theme,
                None => self.0.push((id.clone(), theme)),
            }
        }
    }
}
