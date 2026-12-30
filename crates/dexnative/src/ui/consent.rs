//! The question whether a plugin may have what it asks for. It is drawn over
//! everything, plugins' panels and menus included, and while it shows nothing
//! below the title bar takes input, so no plugin can cover it or press it.

mod paint;

use super::layout::TITLE_BAR_GAP;
use super::menu::{MenuAction, TITLE_BAR};
use super::quad::Rect;
use std::collections::HashSet;

/// Seconds before a sensitive permission can be allowed.
pub const WAIT: f32 = 5.0;
/// Seconds before anything can be allowed, so that a press already on its way
/// when the question appears does not answer it.
pub const ARM: f32 = 0.6;

const WIDTH: f32 = 480.0;
const PADDING: f32 = 22.0;
const HEADING: f32 = 76.0;
const LINE: f32 = 18.0;
/// The room of the two buttons, the gaps above and below them included.
const BUTTONS: f32 = 74.0;
/// Characters that fit on one line beside a switch.
const PER_LINE: usize = 54;
/// Characters that fit across the card.
const ACROSS: usize = 66;

/// One thing a plugin asks to be allowed.
#[derive(Debug, Clone, PartialEq)]
pub struct Asked {
    /// The permission's name, as it is given back.
    pub name: String,
    /// What it lets the plugin do, in Dexcord's words.
    pub tells: String,
    /// The author's reason, in the author's words; empty for none.
    pub reason: String,
    /// The plugin can do without it: it has a switch.
    pub optional: bool,
    /// Whether an optional one starts switched on.
    pub on: bool,
    /// Reads private content or speaks for the user: allowing it takes a wait
    /// and a tick.
    pub sensitive: bool,
    /// The name of another one without which this one is of no use.
    pub needs: Option<String>,
    /// The plugin came to need it after the user's last answer.
    pub added: bool,
}

impl Asked {
    /// What the question says of it. The plugin's own page, where a row has a
    /// fixed height, shows `tells` alone.
    pub fn line(&self) -> String {
        match self.added {
            true => format!("Not allowed before: {}", self.tells),
            false => self.tells.clone(),
        }
    }
}

/// Everything one plugin asks for.
#[derive(Debug, Clone, PartialEq)]
pub struct ConsentRequest {
    pub plugin: String,
    pub asked: Vec<Asked>,
    pub warnings: Vec<String>,
}

/// Where the parts of the question sit, before shrinking to fit the window.
#[derive(Debug, Clone)]
pub struct Sheet {
    pub card: Rect,
    /// One per permission asked for, with the switch of an optional one.
    pub blocks: Vec<(Rect, Option<Rect>)>,
    pub warnings: Vec<Rect>,
    /// The box to tick, when something sensitive would be allowed.
    pub tick: Option<Rect>,
    pub refuse: Rect,
    pub allow: Rect,
    /// How much the whole is shrunk: a point of the window is that point
    /// divided by this on the sheet.
    pub fit: f32,
}

/// The questions waiting, the first of them shown.
#[derive(Debug, Default)]
pub struct Consent {
    pending: Vec<ConsentRequest>,
    /// Which of the shown question's permissions would be allowed.
    on: Vec<bool>,
    ticked: bool,
    waited: f32,
    /// Time the shown question has been on screen.
    seen: f32,
    /// Plugins whose question was put off until Discord starts again.
    later: HashSet<String>,
    /// A question the user opened from the menu, shown before the others.
    reviewing: Option<ConsentRequest>,
}

impl Consent {
    /// Replace the questions waiting. One already showing goes on as it was
    /// unless it changed.
    pub fn ask(&mut self, requests: Vec<ConsentRequest>) {
        let shown = self.asking().cloned();
        self.pending = requests;
        self.pending.retain(|r| !self.later.contains(&r.plugin));
        if let Some(shown) = &shown {
            // Stay on the question being read, wherever it now stands.
            if let Some(at) = self.pending.iter().position(|r| r == shown) {
                self.pending.swap(0, at);
            }
        }
        if self.asking() != shown.as_ref() {
            self.start();
        }
    }

    /// Let the user change what a plugin may do: the question, as they asked
    /// to see it.
    pub fn review(&mut self, request: ConsentRequest) {
        self.later.remove(&request.plugin);
        self.pending.retain(|r| r.plugin != request.plugin);
        self.reviewing = Some(request);
        self.start();
    }

    /// Whether the shown question was opened by the user.
    pub fn reviewing(&self) -> bool {
        self.reviewing.is_some()
    }

    /// Drop a review of a plugin that is not there any more.
    pub(super) fn keep_review_of(&mut self, there: impl Fn(&str) -> bool) {
        if (self.reviewing.as_ref()).is_some_and(|r| !there(&r.plugin)) {
            self.reviewing = None;
            self.start();
        }
    }

    fn start(&mut self) {
        let asked = self.asking().map(|r| r.asked.as_slice());
        self.on = (asked.unwrap_or_default().iter())
            .map(|a| !a.optional || a.on)
            .collect();
        self.ticked = false;
        self.waited = 0.0;
        self.seen = 0.0;
    }

    /// Whether the question has been there long enough for a press to mean it.
    fn armed(&self) -> bool {
        self.seen >= ARM
    }

    pub fn asking(&self) -> Option<&ConsentRequest> {
        self.reviewing.as_ref().or(self.pending.first())
    }

    /// Whether something that would be allowed needs the wait and the tick.
    pub fn sensitive(&self) -> bool {
        self.asking().is_some_and(|request| {
            (request.asked.iter().zip(&self.on)).any(|(asked, on)| *on && asked.sensitive)
        })
    }

    /// Seconds still to wait before allowing.
    pub fn wait_left(&self) -> f32 {
        let wait = if self.sensitive() { WAIT } else { ARM };
        (wait - self.waited).max(0.0)
    }

    pub fn can_allow(&self) -> bool {
        self.asking().is_some() && self.wait_left() == 0.0 && (!self.sensitive() || self.ticked)
    }

    /// Count time the question has been on screen; returns whether the count is
    /// still running.
    pub fn tick(&mut self, dt: f32) -> bool {
        if self.asking().is_none() || self.wait_left() == 0.0 {
            return false;
        }
        self.waited += dt;
        self.seen += dt;
        true
    }

    /// Leave the shown question: a review is closed, and another one is put
    /// off until Discord starts again.
    pub fn put_off(&mut self) {
        if self.reviewing.take().is_some() {
            self.start();
        } else if !self.pending.is_empty() {
            let request = self.pending.remove(0);
            self.later.insert(request.plugin);
            self.start();
        }
    }

    /// Where everything sits in a window of `view` logical pixels.
    pub fn sheet(&self, view: (f32, f32)) -> Option<Sheet> {
        let request = self.asking()?;
        let heights: Vec<f32> = (request.asked.iter())
            .map(|asked| {
                let lines = wrap(&asked.line(), PER_LINE).len() + reason_lines(asked).len();
                LINE * lines as f32 + 20.0
            })
            .collect();
        let warnings: Vec<f32> = (request.warnings.iter())
            .map(|warning| LINE * wrap(warning, ACROSS).len() as f32 + 4.0)
            .collect();
        let sensitive = self.sensitive();
        // Kept free whether or not it shows, so that nothing moves under the
        // pointer as a switch is turned.
        let room = request.asked.iter().any(|asked| asked.sensitive);
        let height = HEADING
            + heights.iter().map(|h| h + 8.0).sum::<f32>()
            + warnings.iter().sum::<f32>()
            + if room { 40.0 } else { 0.0 }
            + BUTTONS;
        let fit = ((view.1 - TITLE_BAR - TITLE_BAR_GAP) / height).clamp(0.1, 1.0);
        let (wide, high) = (view.0 / fit, view.1 / fit);
        let width = WIDTH.min(wide - 32.0);
        let card = Rect::new(
            ((wide - width) / 2.0).round(),
            ((high - height) / 2.0).max((TITLE_BAR + 6.0) / fit).round(),
            width,
            height,
        );

        let left = card.x + PADDING;
        let inner = card.w - PADDING * 2.0;
        let mut top = card.y + HEADING;
        let blocks = (request.asked.iter().zip(&heights))
            .map(|(asked, height)| {
                let block = Rect::new(left, top, inner, *height);
                top += height + 8.0;
                let switch = (asked.optional)
                    .then(|| Rect::new(block.x + block.w - 54.0, block.y + 10.0, 42.0, 22.0));
                (block, switch)
            })
            .collect();
        let warnings = (warnings.iter())
            .map(|height| {
                let line = Rect::new(left, top, inner, *height);
                top += height;
                line
            })
            .collect();
        let tick = sensitive.then(|| Rect::new(left, top + 6.0, inner, 28.0));
        if room {
            top += 40.0;
        }
        let half = (inner - 12.0) / 2.0;
        Some(Sheet {
            card,
            blocks,
            warnings,
            tick,
            refuse: Rect::new(left, top + 16.0, half, 36.0),
            allow: Rect::new(left + half + 12.0, top + 16.0, half, 36.0),
            fit,
        })
    }

    /// Whether a press at this point of the window does something.
    pub fn clickable(&self, x: f32, y: f32, view: (f32, f32)) -> bool {
        let Some(sheet) = self.sheet(view).filter(|_| self.armed()) else {
            return false;
        };
        let (x, y) = (x / sheet.fit, y / sheet.fit);
        let switches = sheet.blocks.iter().filter_map(|(_, switch)| *switch);
        sheet.refuse.contains(x, y)
            || (self.can_allow() && sheet.allow.contains(x, y))
            || sheet.tick.is_some_and(|tick| tick.contains(x, y))
            || switches.into_iter().any(|switch| switch.contains(x, y))
    }

    /// Handle a primary click. Only the question's own parts answer to one.
    pub fn click(&mut self, x: f32, y: f32, view: (f32, f32)) -> Option<MenuAction> {
        // A press on its way as the question appeared answers nothing.
        let sheet = self.sheet(view).filter(|_| self.armed())?;
        let (x, y) = (x / sheet.fit, y / sheet.fit);
        if let Some(at) = (sheet.blocks.iter())
            .position(|(_, switch)| switch.is_some_and(|switch| switch.contains(x, y)))
        {
            let asked = &self.asking()?.asked;
            let mut on = self.on.clone();
            switch_one(asked, &mut on, at, !self.on[at]);
            // Something sensitive newly switched on is waited for in full.
            let more = (asked.iter().zip(&on).zip(&self.on))
                .any(|((asked, now), before)| asked.sensitive && *now && !before);
            self.on = on;
            if more {
                self.ticked = false;
                self.waited = 0.0;
            }
            return None;
        }
        if sheet.tick.is_some_and(|tick| tick.contains(x, y)) {
            self.ticked = !self.ticked;
            return None;
        }
        let allowed = sheet.allow.contains(x, y) && self.can_allow();
        if !allowed && !sheet.refuse.contains(x, y) {
            return None;
        }
        let request = match self.reviewing.take() {
            // Leaving a review changes nothing.
            Some(_) if !allowed => {
                self.start();
                return None;
            }
            Some(request) => request,
            None => self.pending.remove(0),
        };
        let action = if allowed {
            let granted = (request.asked.iter().zip(&self.on))
                .filter(|(_, on)| **on)
                .map(|(asked, _)| asked.name.clone())
                .collect();
            MenuAction::Allow {
                plugin: request.plugin,
                granted,
            }
        } else {
            MenuAction::Refuse {
                plugin: request.plugin,
            }
        };
        self.start();
        Some(action)
    }
}

/// Set the switch of `asked[at]` in `on`; with it goes on what it needs, or
/// goes off what needs it.
pub(super) fn switch_one(asked: &[Asked], on: &mut [bool], at: usize, to: bool) {
    on[at] = to;
    for (other, one) in asked.iter().enumerate() {
        if to && asked[at].needs.as_ref() == Some(&one.name) {
            on[other] = true;
        }
        if !to && one.needs.as_ref() == Some(&asked[at].name) {
            on[other] = false;
        }
    }
}

/// The lines of the author's reason, said to be the author's.
fn reason_lines(asked: &Asked) -> Vec<String> {
    if asked.reason.is_empty() {
        return Vec::new();
    }
    wrap(&format!("The author says: {}", asked.reason), PER_LINE)
}

/// `text` broken into lines of at most `most` characters, at spaces where
/// there are any.
pub(super) fn wrap(text: &str, most: usize) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in text.split_whitespace() {
        let mut word: Vec<char> = word.chars().collect();
        loop {
            let line = lines.last_mut().expect("there is always a line");
            let used = line.chars().count();
            let space = usize::from(used > 0);
            if used + space + word.len() <= most {
                if space == 1 {
                    line.push(' ');
                }
                line.extend(word.iter());
                break;
            }
            if used == 0 {
                // A word longer than a line is cut.
                line.extend(word.drain(..most));
            }
            lines.push(String::new());
        }
    }
    lines
}
