//! The folder a host's new sessions start in.
use super::NewSession;

impl NewSession {
    /// Start in `directory`, unless the launch named a folder with `--dir`.
    pub fn or_in(mut self, directory: Option<String>) -> Self {
        self.cwd = self.cwd.or(directory);
        self
    }
}

#[cfg(test)]
mod tests {
    use crate::connection::Options;

    #[test]
    fn dir_wins_over_the_hosts_session_directory() {
        for (args, cwd) in [
            (["rex-rune", "--new", "work"], "/home/me/Work"),
            (["rex-rune", "--dir", "/d"], "/d"),
        ] {
            let args = args.into_iter().map(String::from);
            let options = Options::try_from_arguments(args, false).unwrap();
            let new = options.new_session(None).unwrap();
            let new = new.or_in(Some("/home/me/Work".into()));
            assert_eq!(new.cwd.as_deref(), Some(cwd));
        }
    }
}
