//! The page about one plugin: what Dexcord knows of it, and apart from that
//! what its manifest says. It opens from the plugin's own page.

use super::consent::wrap;
use super::layout::{HEADER, PADDING};
use super::menu::{Menu, MenuAction};
use super::quad::{Quad, Rect};
use super::style::{TEXT, TEXT_DIM};
use super::text::TextPainter;

/// The step from one line to the next.
const LINE: f32 = 16.0;
/// Width of the column of a field's name.
const LABEL: f32 = 96.0;
/// Characters of a value that fit beside its name.
const ACROSS: usize = 54;
/// Most lines of the page: the menu does not scroll, and a longer page would
/// shrink all of it in a low window.
const MOST: usize = 20;
/// Width of the button that opens the page.
pub(super) const BUTTON: f32 = 72.0;

/// One line of the page.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Line {
    /// In the left column: a field's name, on its first line, or a heading.
    pub label: String,
    /// Beside it; a heading has none, and a line left empty has neither.
    pub text: String,
}

/// What the page says of one plugin, laid out when the plugin is read: it is
/// measured in every frame.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Details {
    lines: Vec<Line>,
}

impl Details {
    /// The page of the plugin `name`: `known` is what Dexcord knows of it,
    /// `claimed` what it says of itself, each as names and values. Values are
    /// drawn as they are, so they must hold no character that changes how
    /// other text shows.
    pub fn new(name: &str, known: &[(&str, String)], claimed: &[(&str, String)]) -> Self {
        let mut lines = Vec::new();
        for (heading, fields) in [
            ("What Dexcord knows", known),
            ("What the plugin says of itself, unchecked", claimed),
        ] {
            if fields.is_empty() {
                continue;
            }
            // Room between the two.
            if !lines.is_empty() {
                lines.push(Line::default());
            }
            lines.push(Line {
                label: heading.to_string(),
                text: String::new(),
            });
            for (label, value) in fields {
                let parts = (value.lines())
                    .flat_map(|line| wrap(line, ACROSS))
                    .filter(|part| !part.is_empty());
                lines.extend(parts.enumerate().map(|(at, text)| Line {
                    label: match at {
                        0 => (*label).to_string(),
                        _ => String::new(),
                    },
                    text,
                }));
            }
        }
        if lines.len() > MOST {
            let rest = wrap(&format!("The rest: dexcli plugin info {name}"), ACROSS);
            lines.truncate(MOST.saturating_sub(rest.len()));
            lines.extend(rest.into_iter().map(|text| Line {
                label: String::new(),
                text,
            }));
        }
        Self { lines }
    }

    pub fn lines(&self) -> &[Line] {
        &self.lines
    }

    pub(super) fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    pub(super) fn height(&self) -> f32 {
        LINE * self.lines.len() as f32
    }
}

impl Menu {
    /// Whether the page about a plugin shows, in place of its own.
    pub fn showing_about(&self) -> bool {
        self.about
    }

    /// Where the button on a plugin's page that opens it sits.
    pub fn about_button_rect(&self) -> Rect {
        Self::about_button_in(self.panel_rect())
    }

    pub(super) fn about_button_in(panel: Rect) -> Rect {
        let x = panel.x + panel.w - PADDING - BUTTON;
        Rect::new(x, panel.y + 26.0, BUTTON, 26.0)
    }

    /// Whether the page of plugin `index` offers it.
    pub(super) fn offers_about(&self, index: usize) -> bool {
        (self.rows.get(index)).is_some_and(|row| !row.plugin.details.is_empty())
    }

    /// Whether a press at this point of a plugin's page, or of the page about
    /// it, does something.
    pub(super) fn clickable_on_plugin(&self, index: usize, x: f32, y: f32) -> bool {
        if self.about {
            return self.back_rect().contains(x, y);
        }
        let about = self.offers_about(index) && self.about_button_rect().contains(x, y);
        about || self.clickable_on_page(index, x, y)
    }

    /// Handle a click inside the panel while either of the two shows.
    pub(super) fn click_plugin(&mut self, index: usize, x: f32, y: f32) -> Option<MenuAction> {
        if self.about {
            if self.back_rect().contains(x, y) {
                self.turn_to(Some(index));
            }
            return None;
        }
        if self.offers_about(index) && self.about_button_rect().contains(x, y) {
            self.turn_to(Some(index));
            self.about = true;
            return None;
        }
        self.click_page(index, x, y)
    }

    pub(super) fn paint_about(
        &self,
        index: usize,
        panel: Rect,
        alpha: f32,
        text: &mut TextPainter,
        out: &mut Vec<Quad>,
    ) {
        let Some(row) = self.rows.get(index).map(|row| &row.plugin) else {
            return;
        };
        self.paint_back(alpha, out);
        self.paint_header(&row.name, "About this plugin", 0.0, panel, alpha, text, out);
        let left = panel.x + PADDING;
        let mut baseline = panel.y + HEADER + 12.0;
        for line in row.details.lines() {
            if line.text.is_empty() {
                let wide = panel.w - PADDING * 2.0;
                let at = (left, baseline);
                text.draw(&line.label, at, 13.0, wide, TEXT.fade(alpha), out);
            } else {
                let at = (left, baseline);
                text.draw(&line.label, at, 12.0, LABEL, TEXT_DIM.fade(alpha), out);
                let at = (left + LABEL, baseline);
                let wide = panel.w - PADDING * 2.0 - LABEL;
                text.draw(&line.text, at, 12.0, wide, TEXT.fade(alpha), out);
            }
            baseline += LINE;
        }
    }
}
