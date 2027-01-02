//! What keys and the pointer do to the menu.

use super::{Menu, MenuAction, TITLE_BAR};
use crate::ui::quad::Rect;
use crate::ui::sections::Section;

impl Menu {
    /// Whether a key message (its number and virtual key) stays with the menu.
    /// While open it takes every press; releases pass, so no key Discord saw
    /// go down stays held, and so does `Alt+F4`.
    pub fn takes_key(&self, message: u32, key: usize) -> bool {
        const KEY_DOWN: u32 = 0x100;
        const CHAR: u32 = 0x102;
        const DEAD_CHAR: u32 = 0x103;
        const SYSTEM_KEY_DOWN: u32 = 0x104;
        const SYSTEM_CHAR: u32 = 0x106;
        const F4: usize = 0x73;
        self.is_modal()
            && match message {
                KEY_DOWN | CHAR | DEAD_CHAR | SYSTEM_CHAR => true,
                SYSTEM_KEY_DOWN => key != F4,
                _ => false,
            }
    }

    /// What `Esc` does: put a question off, go one level up in the menu, or
    /// else close it.
    pub fn escape(&mut self) {
        self.stale = true;
        if self.consent.asking().is_some() {
            self.consent.put_off();
        } else if self.section.is_some() {
            self.up();
        } else {
            self.close();
        }
    }

    /// Whether the menu owns this point, so Discord should not receive it.
    /// While open it is modal below the title bar.
    pub fn captures(&self, x: f32, y: f32) -> bool {
        self.holds(x, y) || (self.is_modal() && y >= TITLE_BAR)
    }

    /// Whether this point is the button's, or the open menu's that stretched
    /// out of it: there the window is Dexcord's even where the title bar was.
    pub fn holds(&self, x: f32, y: f32) -> bool {
        if self.on_button(x, y) {
            return true;
        }
        let button = self.button_rect();
        let panel = self.panel_rect().scaled(self.fit());
        let neck = Rect::new(button.x, button.y, button.w, panel.y - button.y);
        self.is_open() && (neck.contains(x, y) || panel.contains(x, y))
    }

    pub fn pointer_moved(&mut self, x: f32, y: f32) {
        self.pointer = (x, y);
        // What lights up under the pointer is drawn anew.
        self.stale |= self.is_modal();
        let over_button = self.on_button(x, y);
        self.button_hover.target = f32::from(u8::from(over_button));
        let panel = self.panel_rect();
        let (x, y) = self.panel_pointer();
        let tiles = self.is_open() && self.section.is_none();
        for section in Section::ALL {
            let over = tiles && Self::tile_in(panel, section).contains(x, y);
            self.tile_hover[section as usize].target = f32::from(u8::from(over));
        }
        let listed = self.is_open() && self.section == Some(Section::Plugins);
        let listed = listed && self.page.is_none() && !self.overview;
        for (index, row) in self.rows.iter_mut().enumerate() {
            let over = listed && Self::row_rect(panel, index).contains(x, y);
            row.hover.target = f32::from(u8::from(over));
        }
    }

    /// Whether a press at this point does something, so the pointer shows it.
    pub fn clickable(&self, x: f32, y: f32) -> bool {
        if self.consent.asking().is_some() {
            return self.consent.clickable(x, y, self.view);
        }
        if self.on_button(x, y) {
            return true;
        }
        if !self.is_open() {
            return false;
        }
        let panel = self.panel_rect();
        let (x, y) = (x / self.fit(), y / self.fit());
        if !panel.contains(x, y) {
            return false;
        }
        let Some(section) = self.section else {
            return Section::ALL
                .into_iter()
                .any(|tile| Self::tile_in(panel, tile).contains(x, y));
        };
        let bar = Self::bar_in(panel).contains(x, y);
        if let Some(plugin) = self.page {
            return bar || self.clickable_on_plugin(plugin, x, y);
        }
        bar || match section {
            _ if self.overview => false,
            Section::Plugins => {
                (0..self.rows.len()).any(|i| Self::row_rect(panel, i).contains(x, y))
            }
            Section::Themes => {
                (0..self.themes.len()).any(|i| Self::card_in(panel, i).contains(x, y))
            }
            Section::Settings => {
                (0..self.preferences.len()).any(|i| self.preference_rect(i).contains(x, y))
            }
        }
    }

    /// Handle a primary click. Clicking outside the open panel closes it.
    pub fn click(&mut self, x: f32, y: f32) -> Option<MenuAction> {
        self.stale = true;
        // A question is answered before anything else is done.
        if self.consent.asking().is_some() {
            return self.consent.click(x, y, self.view);
        }
        if self.on_button(x, y) {
            if self.is_open() {
                self.close();
            } else {
                self.open();
            }
            return None;
        }
        if !self.is_open() {
            return None;
        }
        let panel = self.panel_rect();
        let shown = self.shape().1.contains(x, y);
        let (x, y) = (x / self.fit(), y / self.fit());
        if !panel.contains(x, y) {
            // What is still on its way up is the menu's all the same.
            if !shown {
                self.close();
            }
            return None;
        }
        let Some(section) = self.section else {
            let tile = Section::ALL
                .into_iter()
                .find(|tile| Self::tile_in(panel, *tile).contains(x, y));
            if let Some(tile) = tile {
                self.enter(tile);
            }
            return None;
        };
        let bar = Self::bar_in(panel).contains(x, y);
        if let Some(plugin) = self.page {
            // The button to the page about the plugin lies on the bar.
            let about = !self.about && self.offers_about(plugin);
            if bar && !(about && self.about_button_rect().contains(x, y)) {
                self.up();
                return None;
            }
            return self.click_plugin(plugin, x, y);
        }
        let holders = section == Section::Plugins
            && !self.overview
            && self.offers_holders()
            && self.holders_button_rect().contains(x, y);
        if holders {
            self.turn_to_holders();
            return None;
        }
        if bar {
            self.up();
            return None;
        }
        match section {
            _ if self.overview => None,
            Section::Plugins => self.click_row(panel, x, y),
            Section::Themes => self.click_theme(panel, x, y),
            Section::Settings => self.click_preference(x, y),
        }
    }

    fn click_theme(&mut self, panel: Rect, x: f32, y: f32) -> Option<MenuAction> {
        let index = (0..self.themes.len()).find(|i| Self::card_in(panel, *i).contains(x, y))?;
        if index == self.theme {
            return None;
        }
        self.themed_from = self.shown_hue();
        self.themed = 0.0;
        self.theme = index;
        Some(MenuAction::SetTheme(index))
    }

    fn click_row(&mut self, panel: Rect, x: f32, y: f32) -> Option<MenuAction> {
        let index = (0..self.rows.len()).find(|i| Self::row_rect(panel, *i).contains(x, y))?;
        if self.rows[index].plugin.has_page() && self.options_rect(index).contains(x, y) {
            self.turn_to(Some(index));
            return None;
        }
        let row = &mut self.rows[index];
        // One that is not allowed is asked about instead.
        if row.plugin.locked {
            if let Some(access) = row.plugin.access.clone() {
                self.consent.review(access);
            }
            return None;
        }
        row.plugin.enabled = !row.plugin.enabled;
        row.knob.target = f32::from(u8::from(row.plugin.enabled));
        row.switched = 0.0;
        Some(MenuAction::SetEnabled {
            name: row.plugin.name.clone(),
            enabled: row.plugin.enabled,
        })
    }
}
