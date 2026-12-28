//! Which of our lists the sidebar shows.
use super::*;

impl Workspace {
    /// The list by state itself is on screen, with its numbers, pins and snoozed tabs.
    pub fn lists_by_state(&self) -> bool {
        self.by_state() && !self.settings.interface.sidebar_activity
    }

    /// Whether the docked Focus Rail is currently visible.
    pub fn focus_rail_active(&self) -> bool {
        self.sidebar.is_open()
            && !self.by_state()
            && self.settings.interface.sidebar_mode
                == rex_rune::settings::interface::SidebarMode::Focus
    }

    /// Whether typing goes to the rail's "Filter sessions". Hidden with the rail, the field
    /// keeps its flag, because Rune only writes back to fields that are drawn.
    pub fn typing_in_rail_filter(&self) -> bool {
        self.focus_rail_filter.focused
            && self.effective_sidebar_open()
            && !self.by_state()
            && self.settings.interface.sidebar_mode
                == rex_rune::settings::interface::SidebarMode::Focus
    }

    /// Switch the docked sidebar between Focus and Minimal modes and persist.
    pub fn set_sidebar_mode(&mut self, mode: rex_rune::settings::interface::SidebarMode) {
        self.clear_focus_history_walk();
        self.cancel_rearrange();
        self.settings.interface.sidebar_mode = mode;
        if mode == rex_rune::settings::interface::SidebarMode::Focus {
            self.sidebar.set_open(true);
            if self.by_state() {
                self.settings
                    .set_tab_position(rex_rune::settings::TabPosition::Sidebar);
            }
        }
        self.save();
    }

    /// Flip between Focus and Minimal sidebar modes and ensure the sidebar is open.
    pub fn toggle_sidebar_mode(&mut self) {
        let next = if self.by_state()
            || self.settings.interface.sidebar_mode
                == rex_rune::settings::interface::SidebarMode::Minimal
        {
            rex_rune::settings::interface::SidebarMode::Focus
        } else {
            rex_rune::settings::interface::SidebarMode::Minimal
        };
        self.sidebar.set_open(true);
        self.set_sidebar_mode(next);
    }
}
