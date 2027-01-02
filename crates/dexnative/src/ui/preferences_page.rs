//! Dexcord's own settings, and the versions that run.

use super::layout::{HEADER, PADDING, ROW};
use super::menu::{Menu, MenuAction, Spring};
use super::palette::Palette;
use super::quad::{Quad, Rect};
use super::rows::shortened;
use super::text::TextPainter;

/// The step from one line of the versions to the next, and the room above
/// and below them.
const LINE: f32 = 18.0;
const AROUND: f32 = 14.0;

/// A setting of Dexcord itself: on or off.
#[derive(Debug, Clone, PartialEq)]
pub struct Preference {
    /// What the host knows it by.
    pub key: String,
    pub label: String,
    /// A line under the label saying what it does.
    pub note: String,
    pub on: bool,
}

pub(super) struct Choice {
    pub preference: Preference,
    pub knob: Spring,
}

impl Menu {
    /// Offer these settings, and list these names with their versions.
    pub fn with_preferences(
        mut self,
        preferences: Vec<Preference>,
        versions: Vec<(String, String)>,
    ) -> Self {
        self.preferences = preferences
            .into_iter()
            .map(|preference| Choice {
                knob: Spring::at(f32::from(u8::from(preference.on))),
                preference,
            })
            .collect();
        self.versions = versions;
        self
    }

    /// Where setting `index` of Dexcord's own sits.
    pub fn preference_rect(&self, index: usize) -> Rect {
        Self::row_rect(self.panel_rect(), index)
    }

    /// The height of the settings, bar and all but the bottom.
    pub(super) fn preferences_height(&self) -> f32 {
        let versions = match self.versions.len() {
            0 => 0.0,
            lines => LINE * lines as f32 + AROUND * 2.0,
        };
        HEADER + ROW * self.preferences.len() as f32 + versions
    }

    pub(super) fn click_preference(&mut self, x: f32, y: f32) -> Option<MenuAction> {
        let index =
            (0..self.preferences.len()).find(|i| self.preference_rect(*i).contains(x, y))?;
        let choice = &mut self.preferences[index];
        choice.preference.on = !choice.preference.on;
        choice.knob.target = f32::from(u8::from(choice.preference.on));
        Some(MenuAction::SetPreference {
            key: choice.preference.key.clone(),
            on: choice.preference.on,
        })
    }

    /// Put back the switch of what the host could not carry out, so that the
    /// menu does not show what is not so.
    pub fn undo(&mut self, action: &MenuAction) {
        let MenuAction::SetPreference { key, on } = action else {
            return;
        };
        let mut choices = self.preferences.iter_mut();
        if let Some(choice) = choices.find(|choice| choice.preference.key == *key) {
            choice.preference.on = !on;
            choice.knob.target = f32::from(u8::from(!on));
        }
    }

    pub(super) fn paint_preferences(
        &self,
        panel: Rect,
        palette: Palette,
        text: &mut TextPainter,
        out: &mut Vec<Quad>,
    ) {
        let (x, y) = self.panel_pointer();
        for (index, choice) in self.preferences.iter().enumerate() {
            let (alpha, down) = self.under_bar(index);
            let mut area = Self::row_rect(panel, index);
            let over = area.contains(x, y);
            area.y += down;
            if over {
                out.push(Quad::fill(area, self.tones.hover.fade(alpha)).rounded(8.0));
            }
            let wide = area.w - 74.0;
            let label = shortened(&choice.preference.label, 14.0, wide, text);
            let at = (area.x + 10.0, area.y + 22.0);
            text.draw(&label, at, 14.0, wide, self.tones.text.fade(alpha), out);
            let note = shortened(&choice.preference.note, 12.0, wide, text);
            let at = (area.x + 10.0, area.y + 40.0);
            text.draw(&note, at, 12.0, wide, self.tones.faint.fade(alpha), out);
            let track = Rect::new(area.x + area.w - 52.0, area.y + 15.0, 42.0, 22.0);
            self.paint_switch(track, choice.knob.value, palette, alpha, out);
        }

        let (alpha, down) = self.under_bar(self.preferences.len());
        let mut baseline = panel.y + HEADER + ROW * self.preferences.len() as f32 + down;
        baseline += AROUND + 12.0;
        let right = panel.x + panel.w - PADDING;
        for (name, version) in &self.versions {
            let dim = self.tones.faint.fade(alpha);
            let at = (panel.x + PADDING, baseline);
            text.draw(name, at, 12.0, panel.w / 2.0, dim, out);
            let at = (right - text.width(version, 12.0), baseline);
            text.draw(version, at, 12.0, panel.w / 2.0, dim, out);
            baseline += LINE;
        }
    }
}
