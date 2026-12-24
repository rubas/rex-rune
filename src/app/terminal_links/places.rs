//! Where the program of each pane is, which is where the short paths that it prints start.
use super::*;
use crate::app::term::Term;
use rex_rune::connection::titles::Place;

impl Workspace {
    /// Hands the panes of a host what it says of their programs.
    pub(in crate::app) fn note_places(&mut self, index: usize) {
        let host = &self.hosts[index];
        for ((id, block), term) in &mut self.terminals {
            if *id == host.id {
                let place = host.model.places.get(block);
                term.set_place(place.unwrap_or(&Place::default()));
            }
        }
    }
}

impl Term {
    /// A program that changes its folder changes what a short path means, also under the pointer.
    fn set_place(&mut self, place: &Place) {
        if self.place == *place {
            return;
        }
        self.place = place.clone();
        let live = {
            let model = self.connection.model.lock().expect("terminal model");
            model.connected && model.control_connected
        };
        self.look_again(live);
    }

    /// The same cell may hold a different link, or none, after output.
    pub(in crate::app) fn look_again(&mut self, live: bool) {
        let Some((index, previous)) = self.link.take() else {
            return;
        };
        let file = matches!(
            previous.target,
            Target::LocalPath(_) | Target::RemotePath(_)
        );
        let options = LinkOptions {
            files: live && matches!(previous.target, Target::LocalPath(_)),
            // The end of a page's name can have come after the rest of it.
            pages: live && PAGES && (file || matches!(previous.target, Target::Page(_))),
            apps: live && matches!(previous.target, Target::App(_)),
            remote: live && matches!(previous.target, Target::RemotePath(_)),
        };
        self.link = self.link_in(index, options).map(|link| (index, link));
    }

    pub(in crate::app) fn link_in(&self, index: usize, options: LinkOptions) -> Option<Link> {
        self.frame.as_ref()?.link_in(index, options, &self.place)
    }
}
