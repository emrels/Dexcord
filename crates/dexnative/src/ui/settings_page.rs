//! The page of one plugin's settings: its controls, layout, input and look.

use super::about_page;
use super::layout::ROW;
use super::menu::{Menu, MenuAction};
use super::palette::Palette;
use super::permission_page::access_height;
use super::quad::{Hsla, Quad, Rect};
use super::text::TextPainter;

/// How one setting is shown and changed.
#[derive(Debug, Clone, PartialEq)]
pub enum Control {
    Toggle(bool),
    Choice {
        options: Vec<String>,
        selected: usize,
    },
    Number {
        value: i64,
        min: i64,
        max: i64,
    },
    /// Shown, but not changeable from the menu.
    Fixed(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Setting {
    pub key: String,
    pub label: String,
    pub control: Control,
}

/// The value a setting was changed to.
#[derive(Debug, Clone, PartialEq)]
pub enum SettingValue {
    Toggle(bool),
    /// Index into the options of a [`Control::Choice`].
    Choice(usize),
    Number(i64),
}

impl Menu {
    /// The plugin whose settings are shown, if not the list of plugins.
    pub fn page(&self) -> Option<usize> {
        self.page
    }

    /// Where the button opening the settings of plugin `index` sits.
    pub fn options_rect(&self, index: usize) -> Rect {
        Self::options_in(Self::row_rect(self.panel_rect(), index))
    }

    pub(super) fn options_in(row: Rect) -> Rect {
        Rect::new(row.x + row.w - 92.0, row.y + 13.0, 30.0, 26.0)
    }

    /// Where setting `index` of the shown page sits.
    pub fn setting_rect(&self, index: usize) -> Rect {
        Self::row_rect(self.panel_rect(), index)
    }

    /// Where the `-` of number setting `index` sits.
    pub fn minus_rect(&self, index: usize) -> Rect {
        let area = Self::control_in(self.setting_rect(index));
        Rect::new(area.x, area.y, 30.0, area.h)
    }

    /// Where the `+` of number setting `index` sits.
    pub fn plus_rect(&self, index: usize) -> Rect {
        let area = Self::control_in(self.setting_rect(index));
        Rect::new(area.x + area.w - 30.0, area.y, 30.0, area.h)
    }

    /// Where the way back to the plugin list sits, where the list has its mark.
    pub fn back_rect(&self) -> Rect {
        let panel = self.panel_rect();
        Rect::new(panel.x + 10.0, panel.y + 15.0, 30.0, 30.0)
    }

    fn control_in(row: Rect) -> Rect {
        Rect::new(row.x + row.w - 146.0, row.y + 13.0, 132.0, 26.0)
    }

    pub(super) fn clickable_on_page(&self, plugin: usize, x: f32, y: f32) -> bool {
        let Some(row) = self.rows.get(plugin) else {
            return false;
        };
        let settings = row.plugin.settings.iter().enumerate();
        self.back_rect().contains(x, y)
            || self.clickable_permission(plugin, x, y)
            || settings
                .into_iter()
                .any(|(i, setting)| match setting.control {
                    Control::Toggle(_) | Control::Choice { .. } => {
                        self.setting_rect(i).contains(x, y)
                    }
                    Control::Number { value, min, max } => {
                        (value > min && self.minus_rect(i).contains(x, y))
                            || (value < max && self.plus_rect(i).contains(x, y))
                    }
                    Control::Fixed(_) => false,
                })
    }

    /// Handle a click inside the panel while a settings page shows.
    pub(super) fn click_page(&mut self, plugin: usize, x: f32, y: f32) -> Option<MenuAction> {
        if self.back_rect().contains(x, y) {
            self.turn_to(None);
            return None;
        }
        let count = self.rows.get(plugin)?.plugin.settings.len();
        let Some(index) = (0..count).find(|i| self.setting_rect(*i).contains(x, y)) else {
            return self.click_permissions(plugin, x, y);
        };
        let minus = self.minus_rect(index).contains(x, y);
        let plus = self.plus_rect(index).contains(x, y);
        let row = &mut self.rows[plugin];
        let setting = &mut row.plugin.settings[index];
        let value = match &mut setting.control {
            Control::Toggle(on) => {
                *on = !*on;
                row.knobs[index].target = f32::from(u8::from(*on));
                SettingValue::Toggle(*on)
            }
            Control::Choice { options, selected } => {
                *selected = (*selected + 1) % options.len().max(1);
                SettingValue::Choice(*selected)
            }
            Control::Number { value, min, max } => {
                let step = i64::from(plus) - i64::from(minus);
                let next = value.saturating_add(step).clamp(*min, *max);
                if next == *value {
                    return None;
                }
                *value = next;
                SettingValue::Number(next)
            }
            Control::Fixed(_) => return None,
        };
        Some(MenuAction::SetSetting {
            plugin: row.plugin.name.clone(),
            key: setting.key.clone(),
            value,
        })
    }

    pub(super) fn paint_page(
        &self,
        plugin: usize,
        panel: Rect,
        palette: Palette,
        alpha: f32,
        text: &mut TextPainter,
        out: &mut Vec<Quad>,
    ) {
        let Some(row) = self.rows.get(plugin) else {
            return;
        };
        let fixed = |s: &Setting| matches!(s.control, Control::Fixed(_));
        let note = if row.plugin.settings.is_empty() && row.plugin.access.is_none() {
            "Nothing to set"
        } else if row.plugin.settings.iter().any(fixed) {
            "Applies within seconds; grey: set with dexcli"
        } else {
            "Applies within seconds"
        };
        self.paint_back(alpha, out);
        let mut beside = 0.0;
        if self.offers_about(plugin) {
            let button = Self::about_button_in(panel);
            self.paint_chip(button, "About", alpha, text, out);
            beside = about_page::BUTTON + 8.0;
        }
        self.paint_header(&row.plugin.name, note, beside, panel, alpha, text, out);
        self.paint_permissions(plugin, palette, alpha, text, out);
        for (index, setting) in row.plugin.settings.iter().enumerate() {
            let area = Self::row_rect(panel, index);
            let (x, y) = self.panel_pointer();
            let lift = if area.contains(x, y) { 1.0 } else { 0.6 };
            out.push(Quad::fill(area, self.tones.hover.fade(alpha * lift)).rounded(8.0));
            let at = (area.x + 10.0, area.y + 31.0);
            let control = match setting.control {
                Control::Toggle(_) => 72.0,
                _ => 162.0,
            };
            text.draw(
                &setting.label,
                at,
                14.0,
                area.w - control,
                self.tones.text.fade(alpha),
                out,
            );

            match &setting.control {
                Control::Toggle(_) => {
                    let track = Rect::new(area.x + area.w - 52.0, area.y + 15.0, 42.0, 22.0);
                    self.paint_switch(track, row.knobs[index].value, palette, alpha, out);
                }
                Control::Choice { options, selected } => {
                    let chip = Self::control_in(area);
                    let label = options.get(*selected).map(String::as_str);
                    self.paint_chip(chip, label.unwrap_or_default(), alpha, text, out);
                }
                Control::Number { value, .. } => {
                    let minus = self.minus_rect(index);
                    let plus = self.plus_rect(index);
                    self.paint_chip(minus, "-", alpha, text, out);
                    self.paint_chip(plus, "+", alpha, text, out);
                    let middle = Rect::new(minus.x + 34.0, minus.y, 64.0, minus.h);
                    centered(
                        &value.to_string(),
                        middle,
                        self.tones.text.fade(alpha),
                        text,
                        out,
                    );
                }
                Control::Fixed(value) => {
                    let area = Self::control_in(area);
                    centered(value, area, self.tones.faint.fade(alpha), text, out);
                }
            }
        }
    }

    /// A small rounded button with a centered label.
    pub(super) fn paint_chip(
        &self,
        chip: Rect,
        label: &str,
        alpha: f32,
        text: &mut TextPainter,
        out: &mut Vec<Quad>,
    ) {
        let (x, y) = self.panel_pointer();
        let lift = if chip.contains(x, y) { 1.0 } else { 0.65 };
        out.push(Quad::fill(chip, self.tones.chip.fade(lift * alpha)).rounded(7.0));
        centered(label, chip, self.tones.text.fade(alpha), text, out);
    }

    /// Height the panel needs for every page it turns to.
    pub(super) fn pages_height(&self) -> f32 {
        let pages = (self.rows.iter())
            .map(|r| ROW * r.plugin.settings.len() as f32 + access_height(&r.plugin));
        pages.fold(self.holders_height(), f32::max)
    }
}

fn centered(label: &str, area: Rect, color: Hsla, text: &mut TextPainter, out: &mut Vec<Quad>) {
    let wide = area.w - 8.0;
    let left = area.x + ((area.w - text.width(label, 12.0)) / 2.0).max(4.0);
    let baseline = area.y + area.h / 2.0 + 4.0;
    text.draw(label, (left, baseline), 12.0, wide, color, out);
}
