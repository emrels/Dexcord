//! The page about one plugin: what Dexcord knows of it, and apart from that
//! what its manifest says. It opens from the plugin's own page.

use super::layout::{HEADER, PADDING, PANEL_WIDTH};
use super::menu::{Menu, MenuAction};
use super::quad::{Quad, Rect};
use super::text::TextPainter;

/// The step from one line to the next.
const LINE: f32 = 16.0;
/// Width of the column of a field's name.
const LABEL: f32 = 96.0;
/// Width of a heading, and of a value beside its name.
const WIDE: f32 = PANEL_WIDTH - PADDING * 2.0;
const VALUE_WIDE: f32 = WIDE - LABEL;
/// Sizes of a heading and of everything else.
const HEADING_SIZE: f32 = 13.0;
const SIZE: f32 = 12.0;
/// Most lines of the page: the menu does not scroll, and a longer page would
/// shrink all of it in a low window.
const MOST: usize = 20;
/// Most lines of one thing Dexcord knows, so a long address leaves room for
/// the rest.
const MOST_KNOWN: usize = 4;
/// Width of the button that opens the page.
pub(super) const BUTTON: f32 = 72.0;

/// One line of the page.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Line {
    /// In the left column: a field's name, on its first line, or across the
    /// page a heading or Dexcord's note that there is more. A plugin's text
    /// never stands here.
    pub label: String,
    /// Beside it; a line across the page has none, and an empty one neither.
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
    pub fn new(
        name: &str,
        known: &[(&str, String)],
        claimed: &[(&str, String)],
        ruler: &TextPainter,
    ) -> Self {
        let mut lines = Vec::new();
        for (heading, fields, most) in [
            ("What Dexcord knows", known, MOST_KNOWN),
            ("What the plugin says of itself, unchecked", claimed, MOST),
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
                let mut parts: Vec<String> = (value.lines())
                    .flat_map(|line| fitted(line, SIZE, VALUE_WIDE, ruler))
                    .filter(|part| !part.is_empty())
                    .collect();
                if parts.len() > most {
                    parts.truncate(most);
                    if let Some(last) = parts.last_mut() {
                        cut_short(last, ruler);
                    }
                }
                lines.extend(parts.into_iter().enumerate().map(|(at, text)| Line {
                    label: match at {
                        0 => (*label).to_string(),
                        _ => String::new(),
                    },
                    text,
                }));
            }
        }
        if lines.len() > MOST {
            let note = format!("The rest: dexcli plugin info {name}");
            let rest = fitted(&note, HEADING_SIZE, WIDE, ruler);
            lines.truncate(MOST.saturating_sub(rest.len()));
            lines.extend(rest.into_iter().map(|label| Line {
                label,
                text: String::new(),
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
        Rect::new(x, panel.y + 17.0, BUTTON, 26.0)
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
            let at = (left, baseline);
            if line.text.is_empty() {
                text.draw(
                    &line.label,
                    at,
                    HEADING_SIZE,
                    WIDE,
                    self.tones.text.fade(alpha),
                    out,
                );
            } else {
                text.draw(
                    &line.label,
                    at,
                    SIZE,
                    LABEL,
                    self.tones.faint.fade(alpha),
                    out,
                );
                let at = (left + LABEL, baseline);
                text.draw(
                    &line.text,
                    at,
                    SIZE,
                    VALUE_WIDE,
                    self.tones.text.fade(alpha),
                    out,
                );
            }
            baseline += LINE;
        }
    }
}

/// Room left at the end of a line, for the sum of the widths of its characters
/// being rounded otherwise here than as they are drawn.
const SPARE: f32 = 0.5;

/// `text` broken into lines no wider than `most` at `size`, at spaces where
/// there are any. Nothing drawn of them is cut off at the edge.
fn fitted(text: &str, size: f32, most: f32, ruler: &TextPainter) -> Vec<String> {
    let fits = |line: &str| ruler.width(line, size) <= most - SPARE;
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let longer = match line.is_empty() {
            true => word.to_string(),
            false => format!("{line} {word}"),
        };
        if fits(&longer) {
            line = longer;
            continue;
        }
        if !line.is_empty() {
            lines.push(std::mem::take(&mut line));
        }
        // A word wider than a line is cut where the line ends.
        for character in word.chars() {
            line.push(character);
            if !fits(&line) && line.chars().count() > 1 {
                line.pop();
                lines.push(std::mem::replace(&mut line, character.to_string()));
            }
        }
    }
    lines.push(line);
    lines
}

/// End `line`, a value's last one, with dots that say it goes on.
fn cut_short(line: &mut String, ruler: &TextPainter) {
    while !line.is_empty() && ruler.width(&format!("{line}..."), SIZE) > VALUE_WIDE - SPARE {
        line.pop();
    }
    line.push_str("...");
}
