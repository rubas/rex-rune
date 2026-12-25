//! The open terminal has the phone's size while the phone shows it, so that no line is cut off.
use super::{Entry, frame};
use anyhow::{Context, Result};
use rex_rune::connection::{Command, HostCommand, HostConnection, OwnMode};
use std::time::{Duration, Instant};

type Size = (u16, u16);

/// How long a program may take to draw for the new size before the phone shows it anyway.
const DRAWS: Duration = Duration::from_millis(700);

#[derive(Default)]
pub struct Fit {
    wanted: Option<Size>,
    /// What it has from us, and the size it had before.
    given: Option<(Size, Size)>,
    until: Option<Instant>,
}

impl Fit {
    pub fn want(&mut self, size: Option<Size>) {
        self.wanted = size.map(|(cols, rows)| (cols.clamp(20, 500), rows.clamp(5, 300)));
        self.until = None;
    }

    /// Once for each time that the phone asks. A desktop that takes the terminal back keeps it.
    pub fn apply(&mut self, host: &HostConnection, entry: &Entry, now: Size) -> Result<()> {
        let Some(size) = self.wanted.take() else {
            return Ok(());
        };
        // While the phone unfolds, an earlier size can still be on its way.
        if size == now && self.given.is_none_or(|(ours, _)| ours == size) {
            return Ok(());
        }
        let before = self.given.map_or(now, |(_, before)| before);
        self.given = Some((size, before));
        self.until = Some(Instant::now() + DRAWS);
        resize(host, entry, size)
    }

    /// How much longer to wait for the first picture in the new size.
    pub fn wait(&mut self, now: Size) -> Option<Duration> {
        let left = self
            .until
            .filter(|_| self.given.is_some_and(|(size, _)| size != now))
            .and_then(|until| until.checked_duration_since(Instant::now()));
        if left.is_none() {
            self.until = None;
        }
        left
    }

    /// Gives the terminal its own size back, unless someone else gave it another one meanwhile.
    pub fn restore(
        &mut self,
        host: &HostConnection,
        entry: Option<&Entry>,
    ) -> Result<Option<Size>> {
        self.want(None);
        let Some(((ours, before), entry)) = self.given.take().zip(entry) else {
            return Ok(None);
        };
        if frame(host, &entry.id).is_none_or(|(_, f)| (f.cols, f.rows) != ours) {
            return Ok(None);
        }
        resize(host, entry, before)?;
        Ok(Some(before))
    }

    /// The same at the end of the connection, which has to stay until the size has arrived.
    pub fn leave(mut self, host: &HostConnection, entry: Option<&Entry>) -> Result<()> {
        let size = self.restore(host, entry)?;
        let end = Instant::now() + Duration::from_secs(1);
        while let Some((size, entry)) = size.zip(entry)
            && frame(host, &entry.id).is_some_and(|(_, f)| (f.cols, f.rows) != size)
            && Instant::now() < end
        {
            std::thread::sleep(Duration::from_millis(20));
        }
        Ok(())
    }
}

fn resize(host: &HostConnection, entry: &Entry, (cols, rows): Size) -> Result<()> {
    let claim = HostCommand::Claim {
        session: entry.session.clone(),
        blocks: vec![entry.id.clone()],
        mode: OwnMode::Take,
    };
    let resize = HostCommand::Terminal {
        session: entry.session.clone(),
        block: entry.id.clone(),
        // Programs read the size of a cell only to draw images, which the phone doesn't show.
        command: Command::Resize(cols, rows, 8, 16),
    };
    for command in [claim, resize] {
        host.commands.send(command).ok().context("worker stopped")?;
    }
    Ok(())
}
