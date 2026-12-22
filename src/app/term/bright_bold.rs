//! Brighter bold (`terminal.font.bright_bold`): bold text a step further from its ground.
use super::*;
use rex_rune::color::{blend, contrast, on};

impl RunStyle {
    /// The style with bold text lifted, where that raises its contrast. The selection's fill and
    /// the glyphs both ask, so a fill in the text's colour matches it.
    pub(super) fn brightened(
        mut self,
        cell: &Cell,
        default_bg: u32,
        body: u32,
        m: &Metrics,
    ) -> Self {
        if m.bright_bold && m.bold && self.bold && !self.faint {
            let ground = ground_of(cell, default_bg, body);
            let lifted = blend(self.fg, on(ground), 0.45);
            if contrast(lifted, ground) > contrast(self.fg, ground) {
                self.fg = lifted;
            }
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bright_bold_lifts_contrast_without_reducing_it_and_matches_selection() {
        let m_on = metrics_for(
            12.,
            &Typography {
                bright_bold: true,
                ..Typography::default()
            },
        );
        let m_off = metrics_for(12., &Typography::default());

        let make_cell = |fg: u32, bg: u32, bold: bool| Cell {
            text: "A".into(),
            fg,
            bg,
            explicit_bg: bg != 0x2d3539 && bg != 0xfdf6e3,
            underline_color: None,
            style: ghostty_vt::style::Style {
                bold,
                ..Default::default()
            },
            spacer_tail: false,
            link: None,
        };

        let dark_bg = 0x2d3539;
        let dark_fg = 0xd8d4c6;
        let bold_dark = make_cell(dark_fg, dark_bg, true);
        let lifted = RunStyle::of(&bold_dark, dark_bg, dark_bg)
            .brightened(&bold_dark, dark_bg, dark_bg, &m_on)
            .fg;
        assert_eq!(
            RunStyle::of(&bold_dark, dark_bg, dark_bg)
                .brightened(&bold_dark, dark_bg, dark_bg, &m_off)
                .fg,
            dark_fg
        );
        assert!(
            rex_rune::color::contrast(lifted, dark_bg)
                > rex_rune::color::contrast(dark_fg, dark_bg)
        );

        // Regression: explicit black bold text on dark grey #555555 must not blend toward white
        // and disappear into the background.
        let black_on_grey = make_cell(0x000000, 0x555555, true);
        assert_eq!(
            RunStyle::of(&black_on_grey, dark_bg, dark_bg)
                .brightened(&black_on_grey, dark_bg, dark_bg, &m_on)
                .fg,
            0x000000
        );

        // Light theme: bold text darkens toward higher contrast.
        let light_bg = 0xfdf6e3;
        let light_fg = 0x586e75;
        let bold_light = make_cell(light_fg, light_bg, true);
        let lifted_light = RunStyle::of(&bold_light, light_bg, light_bg)
            .brightened(&bold_light, light_bg, light_bg, &m_on)
            .fg;
        assert!(
            rex_rune::color::contrast(lifted_light, light_bg)
                > rex_rune::color::contrast(light_fg, light_bg)
        );

        // Regression: with CellForeground selection background and Theme selection foreground,
        // selection fill and glyph pass both use the resolved bold foreground so text stays visible.
        let sel_colors = TermColors {
            selection_fg: Some(lifted),
            selection: SelectionLook {
                foreground: rex_rune::settings::terminal::SelectionColor::Theme,
                background: rex_rune::settings::terminal::SelectionColor::CellForeground,
                rounded: false,
            },
            ..TermColors::default()
        };
        let resolved = RunStyle::of(&bold_dark, dark_bg, dark_bg)
            .brightened(&bold_dark, dark_bg, dark_bg, &m_on);
        let (sel_bg, sel_fg) = selected_colors(&sel_colors, resolved.fg, dark_bg);
        assert_eq!(sel_bg, lifted);
        assert_ne!(
            sel_bg, sel_fg,
            "selected bold text must stay distinct from its fill"
        );
    }
}
