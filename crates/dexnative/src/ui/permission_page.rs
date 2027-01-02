//! Permissions in the menu: the part of a plugin's page that shows and changes
//! what it may do, and the page listing each permission with the plugins that
//! hold it.

use super::consent::{switch_one, wrap, Asked};
use super::layout::{HEADER, PADDING, ROW};
use super::menu::{Menu, MenuAction, PluginRow};
use super::palette::Palette;
use super::quad::{Quad, Rect};
use super::text::TextPainter;

/// Height of the line that says the permissions begin.
const HEADING: f32 = 28.0;
/// Height the button under them takes.
const BUTTON: f32 = 44.0;
/// Characters of a permission's description that fit beside a switch, and
/// across a row.
const BESIDE: usize = 44;
const ACROSS: usize = 52;
/// Characters of plugin names that fit across a row.
const NAMES: usize = 48;
/// The step from one line of a description to the next.
const LINE: f32 = 14.0;

/// One permission and the plugins that hold it.
#[derive(Debug, Clone, PartialEq)]
pub struct Holders {
    pub name: String,
    pub tells: String,
    pub sensitive: bool,
    pub plugins: Vec<String>,
}

fn asked(row: &PluginRow) -> &[Asked] {
    row.access
        .as_ref()
        .map_or(&[], |access| access.asked.as_slice())
}

/// What the page of `row` adds below its settings.
pub(super) fn access_height(row: &PluginRow) -> f32 {
    match &row.access {
        None => 0.0,
        Some(access) => HEADING + access.asked.iter().map(asked_height).sum::<f32>() + BUTTON,
    }
}

/// The room a permission's row takes: more where its description needs more
/// than two lines.
fn asked_height(asked: &Asked) -> f32 {
    let lines = wrap(&asked.tells, BESIDE).len();
    ROW + LINE * lines.saturating_sub(2) as f32
}

impl Menu {
    /// Each permission somebody holds, the sensitive ones first.
    pub fn holders(&self) -> Vec<Holders> {
        let mut all: Vec<Holders> = Vec::new();
        for row in self.rows.iter().map(|row| &row.plugin) {
            let held = (asked(row).iter()).filter(|a| !row.locked && (!a.optional || a.on));
            for permission in held {
                let at = all.iter().position(|h| h.name == permission.name);
                let at = at.unwrap_or_else(|| {
                    all.push(Holders {
                        name: permission.name.clone(),
                        tells: permission.tells.clone(),
                        sensitive: permission.sensitive,
                        plugins: Vec::new(),
                    });
                    all.len() - 1
                });
                all[at].plugins.push(row.name.clone());
            }
        }
        all.sort_by_key(|holders| !holders.sensitive);
        all
    }

    /// Whether the list of who holds which permission shows.
    pub fn showing_holders(&self) -> bool {
        self.overview
    }

    /// Whether the list of plugins offers that page.
    pub(super) fn offers_holders(&self) -> bool {
        self.rows.iter().any(|row| row.plugin.access.is_some())
    }

    /// Where the button opening that page sits.
    pub fn holders_button_rect(&self) -> Rect {
        Self::holders_button_in(self.panel_rect())
    }

    pub(super) fn holders_button_in(panel: Rect) -> Rect {
        let width = 104.0;
        // Left of the bar's chevron.
        Rect::new(
            panel.x + panel.w - 42.0 - width,
            panel.y + 17.0,
            width,
            26.0,
        )
    }

    fn permissions_top(&self, plugin: usize) -> f32 {
        let settings = (self.rows.get(plugin)).map_or(0, |row| row.plugin.settings.len());
        self.panel_rect().y + HEADER + ROW * settings as f32 + HEADING
    }

    /// Where permission `index` of the page of plugin `plugin` sits.
    pub fn permission_rect(&self, plugin: usize, index: usize) -> Rect {
        let row = Self::row_rect(self.panel_rect(), 0);
        let all = (self.rows.get(plugin)).map_or(&[][..], |r| asked(&r.plugin));
        let above: f32 = all.iter().take(index).map(asked_height).sum();
        let tall = all.get(index).map_or(ROW, asked_height);
        let top = self.permissions_top(plugin) + above;
        Rect::new(row.x, top, row.w, tall - 4.0)
    }

    /// Where the button under the permissions sits: it takes them all back, or
    /// asks about a plugin that is not allowed.
    pub fn access_button_rect(&self, plugin: usize) -> Rect {
        let all = (self.rows.get(plugin)).map_or(&[][..], |r| asked(&r.plugin));
        let above: f32 = all.iter().map(asked_height).sum();
        let top = self.permissions_top(plugin) + above;
        let row = Self::row_rect(self.panel_rect(), 0);
        Rect::new(row.x, top + 4.0, row.w, 32.0)
    }

    /// Whether a press at this point of a plugin's page does something to its
    /// permissions.
    pub(super) fn clickable_permission(&self, plugin: usize, x: f32, y: f32) -> bool {
        let Some(row) = self.rows.get(plugin).map(|row| &row.plugin) else {
            return false;
        };
        let switches = asked(row).iter().enumerate().any(|(i, a)| {
            a.optional && !row.locked && self.permission_rect(plugin, i).contains(x, y)
        });
        switches || (row.access.is_some() && self.access_button_rect(plugin).contains(x, y))
    }

    pub(super) fn click_permissions(
        &mut self,
        plugin: usize,
        x: f32,
        y: f32,
    ) -> Option<MenuAction> {
        if !self.clickable_permission(plugin, x, y) {
            return None;
        }
        let button = self.access_button_rect(plugin).contains(x, y);
        let count = asked(&self.rows[plugin].plugin).len();
        let index = (0..count).find(|i| self.permission_rect(plugin, *i).contains(x, y));
        let row = &mut self.rows[plugin];
        let mut access = row.plugin.access.clone()?;
        let name = row.plugin.name.clone();
        if button {
            if row.plugin.locked {
                self.consent.review(access);
                return None;
            }
            row.plugin.locked = true;
            row.plugin.enabled = false;
            row.knob.target = 0.0;
            return Some(MenuAction::Revoke { plugin: name });
        }
        let index = index?;
        let held = !access.asked[index].on;
        let mut on: Vec<bool> = (access.asked.iter()).map(|a| !a.optional || a.on).collect();
        switch_one(&access.asked, &mut on, index, held);
        for (asked, on) in access.asked.iter_mut().zip(on) {
            asked.on = asked.optional && on;
        }
        let permission = &access.asked[index];
        // Something sensitive is given only by answering the question.
        if held && permission.sensitive {
            self.consent.review(access);
            return None;
        }
        let permission = permission.name.clone();
        row.plugin.access = Some(access);
        Some(MenuAction::SetPermission {
            plugin: name,
            permission,
            held,
        })
    }

    pub(super) fn paint_permissions(
        &self,
        plugin: usize,
        palette: Palette,
        alpha: f32,
        text: &mut TextPainter,
        out: &mut Vec<Quad>,
    ) {
        let Some(row) = self.rows.get(plugin).map(|row| &row.plugin) else {
            return;
        };
        if row.access.is_none() {
            return;
        }
        let heading = match row.locked {
            true if asked(row).is_empty() => "Not allowed; it asks for no permissions",
            true => "Permissions it asks for (not allowed)",
            false => "Permissions",
        };
        let first = self.permission_rect(plugin, 0);
        let at = (first.x + 10.0, first.y - 9.0);
        text.draw(
            heading,
            at,
            12.0,
            first.w,
            self.tones.faint.fade(alpha),
            out,
        );
        for (index, asked) in asked(row).iter().enumerate() {
            let area = self.permission_rect(plugin, index);
            out.push(Quad::fill(area, self.tones.hover.fade(alpha)).rounded(8.0));
            let wide = area.w - 84.0;
            let lines = wrap(&asked.tells, BESIDE);
            let top = if lines.len() > 1 { 18.0 } else { 22.0 };
            let at = (area.x + 10.0, area.y + top);
            text.draw(
                &asked.name,
                at,
                14.0,
                wide,
                self.tones.text.fade(alpha),
                out,
            );
            let mut baseline = area.y + if lines.len() > 1 { 33.0 } else { 40.0 };
            for line in lines {
                let at = (area.x + 10.0, baseline);
                text.draw(&line, at, 12.0, wide, self.tones.faint.fade(alpha), out);
                baseline += LINE;
            }
            if asked.optional && !row.locked {
                let track = Rect::new(area.x + area.w - 52.0, area.y + 15.0, 42.0, 22.0);
                self.paint_switch(track, f32::from(u8::from(asked.on)), palette, alpha, out);
            } else {
                let note = if asked.optional { "optional" } else { "needed" };
                let at = (area.x + area.w - 60.0, area.y + 22.0);
                text.draw(note, at, 11.0, 52.0, self.tones.faint.fade(alpha), out);
            }
        }
        let label = match row.locked {
            true => "Review and allow",
            false => "Take back all permissions",
        };
        self.paint_chip(self.access_button_rect(plugin), label, alpha, text, out);
    }

    pub(super) fn paint_holders(
        &self,
        panel: Rect,
        alpha: f32,
        text: &mut TextPainter,
        out: &mut Vec<Quad>,
    ) {
        self.paint_back(alpha, out);
        let note = "What each plugin may do; change it on its page";
        self.paint_header("Permissions", note, 0.0, panel, alpha, text, out);
        let holders = self.holders();
        if holders.is_empty() {
            let at = (panel.x + PADDING, panel.y + HEADER + 32.0);
            let dim = self.tones.faint.fade(alpha);
            text.draw(
                "No plugin holds any permission",
                at,
                15.0,
                panel.w,
                dim,
                out,
            );
        }
        let mut top = panel.y + HEADER;
        for held in &holders {
            let row = Self::row_rect(panel, 0);
            let lines = wrap(&held.tells, ACROSS);
            let area = Rect::new(row.x, top, row.w, holder_height(held) - 4.0);
            top += holder_height(held);
            out.push(Quad::fill(area, self.tones.hover.fade(alpha)).rounded(8.0));
            let wide = area.w - 28.0;
            let at = (area.x + 10.0, area.y + 20.0);
            text.draw(&held.name, at, 14.0, wide, self.tones.text.fade(alpha), out);
            let mut baseline = area.y + 36.0;
            for line in lines {
                let at = (area.x + 10.0, baseline);
                text.draw(&line, at, 12.0, wide, self.tones.faint.fade(alpha), out);
                baseline += LINE;
            }
            baseline += 3.0;
            for line in plugin_lines(held) {
                let at = (area.x + 10.0, baseline);
                text.draw(&line, at, 13.0, wide, self.tones.text.fade(alpha), out);
                baseline += LINE;
            }
        }
    }

    /// Height the panel needs to list every permission somebody holds.
    pub(super) fn holders_height(&self) -> f32 {
        self.holders().iter().map(holder_height).sum()
    }
}

/// Every plugin that holds it, over as many lines as it takes.
fn plugin_lines(held: &Holders) -> Vec<String> {
    wrap(&held.plugins.join(", "), NAMES)
}

fn holder_height(held: &Holders) -> f32 {
    let lines = wrap(&held.tells, ACROSS).len() + plugin_lines(held).len();
    42.0 + LINE * lines as f32
}
