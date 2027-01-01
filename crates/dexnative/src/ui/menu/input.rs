//! What keys and the pointer do to the menu.

use super::{Menu, MenuAction, TITLE_BAR};
use crate::ui::layout::HEADER;
use crate::ui::quad::Rect;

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

    /// What `Esc` does: put a question off, leave a settings page, or else
    /// close the menu.
    pub fn escape(&mut self) {
        self.stale = true;
        if self.consent.asking().is_some() {
            self.consent.put_off();
        } else if self.about {
            self.turn_to(self.page);
        } else if self.page.is_some() || self.overview {
            self.turn_to(None);
        } else {
            self.close();
        }
    }

    /// Whether the menu owns this point, so Discord should not receive it.
    /// While open it is modal below the title bar.
    pub fn captures(&self, x: f32, y: f32) -> bool {
        self.holds(x, y) || (self.is_modal() && y >= TITLE_BAR)
    }

    /// Whether this point is the button's, or the panel's it grew into: there
    /// the window is Dexcord's even where the title bar was.
    pub fn holds(&self, x: f32, y: f32) -> bool {
        let boxed = self.is_open() && self.panel_rect().scaled(self.fit()).contains(x, y);
        boxed || self.on_button(x, y)
    }

    /// Whether this point of the open panel is where the button was, or its
    /// label now is: a press there that nothing else takes folds it back.
    fn on_handle(&self, x: f32, y: f32) -> bool {
        let home = self.page.is_none() && !self.overview;
        let panel = self.panel_rect();
        let title = Rect::new(panel.x, panel.y, 110.0, HEADER);
        let fit = self.fit();
        self.button_rect().contains(x, y) || (home && title.contains(x / fit, y / fit))
    }

    pub fn pointer_moved(&mut self, x: f32, y: f32) {
        self.pointer = (x, y);
        // What lights up under the pointer is drawn anew.
        self.stale |= self.is_modal();
        let over_button = self.on_button(x, y);
        self.button_hover.target = f32::from(u8::from(over_button));
        let panel = self.panel_rect();
        let (x, y) = self.panel_pointer();
        let open = self.is_open() && self.page.is_none() && !self.overview;
        for (index, row) in self.rows.iter_mut().enumerate() {
            let over = open && Self::row_rect(panel, index).contains(x, y);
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
        if let Some(plugin) = self.page {
            return self.clickable_on_plugin(plugin, x, y);
        }
        if self.overview {
            return self.back_rect().contains(x, y);
        }
        (self.offers_holders() && self.holders_button_rect().contains(x, y))
            || (0..self.themes.len()).any(|i| self.chip_rect(panel, i).contains(x, y))
            || (0..self.rows.len()).any(|i| Self::row_rect(panel, i).contains(x, y))
    }

    /// Handle a primary click. Clicking outside the open panel closes it.
    pub fn click(&mut self, x: f32, y: f32) -> Option<MenuAction> {
        self.stale = true;
        // A question is answered before anything else is done.
        if self.consent.asking().is_some() {
            return self.consent.click(x, y, self.view);
        }
        if !self.is_open() {
            if self.on_button(x, y) {
                self.open();
            }
            return None;
        }
        let panel = self.panel_rect();
        let handle = self.on_handle(x, y);
        let (x, y) = (x / self.fit(), y / self.fit());
        if !panel.contains(x, y) {
            self.close();
            return None;
        }
        // Its own controls come first, wherever they lie.
        let controls = match self.page {
            Some(plugin) => self.clickable_on_plugin(plugin, x, y),
            None if self.overview => self.back_rect().contains(x, y),
            None => self.offers_holders() && self.holders_button_rect().contains(x, y),
        };
        if handle && !controls {
            self.close();
            return None;
        }
        if let Some(plugin) = self.page {
            return self.click_plugin(plugin, x, y);
        }
        if self.overview {
            if self.back_rect().contains(x, y) {
                self.turn_to(None);
            }
            return None;
        }
        if self.offers_holders() && self.holders_button_rect().contains(x, y) {
            self.turn_to_holders();
            return None;
        }
        let chip = (0..self.themes.len()).find(|i| self.chip_rect(panel, *i).contains(x, y));
        if let Some(index) = chip {
            if index == self.theme {
                return None;
            }
            self.themed_from = self.shown_hue();
            self.themed = 0.0;
            self.theme = index;
            return Some(MenuAction::SetTheme(index));
        }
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
