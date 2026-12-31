//! The panels plugins ask for: where they sit, how they look, and which
//! button a press lands on.

use super::menu::TITLE_BAR;
use super::quad::{Hsla, Quad, Rect};
use super::style::{PANEL, RAISED, TEXT, TEXT_DIM, WHITE};
use super::text::TextPainter;
use dexcore::scene::{rgba, Anchor, Item, Panel, PluginScene, UiEvent};

/// Height of the strip naming the plugin above a large panel.
const TAG: f32 = 18.0;
/// A panel with more area than this is tagged with its plugin's name and
/// cannot be see-through, so that it can neither pass for part of Discord nor
/// swallow presses unseen.
const TAGGED_AREA: f32 = 200.0 * 100.0;
/// Narrowest panel whose strip is wide enough to read a plugin's name in.
const NAMED_WIDTH: f32 = 200.0;
/// Least alpha of a tagged panel.
const OPACITY: f32 = 0.9;
/// Most of the window one panel may span, in each direction.
const SPAN: f32 = 0.75;
/// Most quads one plugin may put in a frame: they are rebuilt on Discord's UI
/// thread every time.
const MAX_QUADS: usize = 20_000;
const TEXT_SIZE: f32 = 14.0;

/// What the running plugins show, in logical pixels.
#[derive(Debug, Default)]
pub struct Panels {
    scenes: Vec<PluginScene>,
    view: (f32, f32),
    pointer: (f32, f32),
}

impl Panels {
    /// Show `scenes`, which come in the user's order, from now on: where panels
    /// overlap the first is on top. Returns whether anything changed.
    pub fn set_scenes(&mut self, mut scenes: Vec<PluginScene>) -> bool {
        // They are painted as they are kept, the last one over the others.
        scenes.reverse();
        let changed = self.scenes != scenes;
        self.scenes = scenes;
        changed
    }

    pub fn set_viewport(&mut self, width: f32, height: f32) {
        self.view = (width, height);
    }

    /// The area `panel` covers, its name tag included. It never reaches over
    /// the title bar and its window buttons.
    pub fn bounds(&self, panel: &Panel) -> Rect {
        let (width, height) = self.view;
        let w = panel.width.clamp(0.0, width.max(0.0) * SPAN);
        let tag = if tagged(panel) { TAG } else { 0.0 };
        let h = (panel.height.clamp(0.0, height.max(0.0) * SPAN) + tag)
            .min((height - TITLE_BAR).max(0.0));
        let right = width - w - panel.x;
        let bottom = height - h - panel.y;
        let (x, y) = match panel.anchor {
            Anchor::TopLeft => (panel.x, panel.y),
            Anchor::TopRight => (right, panel.y),
            Anchor::BottomLeft => (panel.x, bottom),
            Anchor::BottomRight => (right, bottom),
            Anchor::Center => ((width - w) / 2.0 + panel.x, (height - h) / 2.0 + panel.y),
        };
        Rect::new(
            x.clamp(0.0, (width - w).max(0.0)),
            y.clamp(TITLE_BAR, (height - h).max(TITLE_BAR)),
            w,
            h,
        )
    }

    fn all(&self) -> impl DoubleEndedIterator<Item = (&str, &Panel)> {
        self.scenes.iter().flat_map(|scene| {
            let plugin = scene.plugin.as_str();
            scene.panels.iter().map(move |panel| (plugin, panel))
        })
    }

    /// The panel on top at this point, with its plugin.
    fn at(&self, x: f32, y: f32) -> Option<(&str, &Panel)> {
        self.all()
            .rev()
            .find(|(_, panel)| self.bounds(panel).contains(x, y))
    }

    /// Whether a panel owns this point, so Discord should not receive it.
    pub fn captures(&self, x: f32, y: f32) -> bool {
        self.at(x, y).is_some()
    }

    /// Follow the pointer. Returns whether a button's highlight or the panel
    /// to be named changed.
    pub fn pointer_moved(&mut self, x: f32, y: f32) -> bool {
        let named = |panels: &Self| panels.unnamed_under_pointer().map(|(_, area)| area);
        let before = (self.hovered(), named(self));
        self.pointer = (x, y);
        before != (self.hovered(), named(self))
    }

    /// The panel under the pointer, with its plugin, if it is too small or
    /// narrow to say itself whose it is.
    pub fn unnamed_under_pointer(&self) -> Option<(&str, Rect)> {
        let (plugin, panel) = self.at(self.pointer.0, self.pointer.1)?;
        let bounds = self.bounds(panel);
        (!tagged(panel) || bounds.w < NAMED_WIDTH).then_some((plugin, bounds))
    }

    /// Whether a panel is under the pointer: it then hides what is below it.
    pub fn holds_pointer(&self) -> bool {
        self.captures(self.pointer.0, self.pointer.1)
    }

    fn hovered(&self) -> Option<UiEvent> {
        self.click(self.pointer.0, self.pointer.1)
    }

    /// The button a press at this point lands on.
    pub fn click(&self, x: f32, y: f32) -> Option<UiEvent> {
        let (plugin, panel) = self.at(x, y)?;
        let content = content_of(self.bounds(panel), panel);
        let button = panel.items.iter().rev().find_map(|item| match item {
            Item::Button {
                id,
                x: left,
                y: top,
                width,
                height,
                ..
            } => Rect::new(content.x + left, content.y + top, *width, *height)
                .contains(x, y)
                .then_some(id),
            _ => None,
        })?;
        content.contains(x, y).then(|| UiEvent {
            plugin: plugin.to_string(),
            panel: panel.id.clone(),
            button: button.clone(),
        })
    }

    /// Append every panel, later ones on top.
    pub fn paint(&self, text: &mut TextPainter, out: &mut Vec<Quad>) {
        let hovered = self.hovered();
        let (mut owner, mut start) = ("", out.len());
        for (plugin, panel) in self.all() {
            if plugin != owner {
                (owner, start) = (plugin, out.len());
            }
            if out.len() - start >= MAX_QUADS {
                continue;
            }
            let bounds = self.bounds(panel);
            let mut background = color(panel.color.as_deref(), PANEL);
            if tagged(panel) {
                background.a = background.a.max(OPACITY);
            }
            out.push(Quad::fill(bounds, background).rounded(panel.radius));
            if tagged(panel) {
                let at = (bounds.x + 8.0, bounds.y + 13.0);
                text.draw(plugin, at, 11.0, bounds.w - 16.0, TEXT_DIM, out);
            }
            let content = content_of(bounds, panel);
            let first = out.len();
            for item in &panel.items {
                if out.len() - start >= MAX_QUADS {
                    break;
                }
                if !shows(item, content) {
                    continue;
                }
                let lit = hovered.as_ref().is_some_and(|hovered| {
                    let id = match item {
                        Item::Button { id, .. } => id,
                        _ => return false,
                    };
                    hovered.plugin == plugin && hovered.panel == panel.id && &hovered.button == id
                });
                paint_item(item, content, lit, text, out);
            }
            for quad in &mut out[first..] {
                quad.clip = Some(content);
            }
        }
    }
}

fn tagged(panel: &Panel) -> bool {
    panel.width * panel.height > TAGGED_AREA
}

/// Whether any of `item` falls inside the panel.
fn shows(item: &Item, content: Rect) -> bool {
    let (x, y, height) = match item {
        Item::Rect { x, y, height, .. } | Item::Button { x, y, height, .. } => (*x, *y, *height),
        Item::Text { x, y, size, .. } => (*x, *y, text_size(*size) * 1.5),
    };
    x < content.w && y < content.h && y + height > 0.0
}

/// Whole pixels only: every size is rasterized and kept.
fn text_size(size: Option<f32>) -> f32 {
    size.unwrap_or(TEXT_SIZE).round().clamp(8.0, 48.0)
}

/// Where a panel's items go: below the name tag.
fn content_of(bounds: Rect, panel: &Panel) -> Rect {
    let tag = if tagged(panel) { TAG } else { 0.0 };
    Rect::new(
        bounds.x,
        bounds.y + tag,
        bounds.w,
        (bounds.h - tag).max(0.0),
    )
}

fn paint_item(item: &Item, content: Rect, lit: bool, text: &mut TextPainter, out: &mut Vec<Quad>) {
    let end = content.x + content.w;
    match item {
        Item::Rect {
            x,
            y,
            width,
            height,
            color: fill,
            radius,
        } => {
            let area = Rect::new(content.x + x, content.y + y, *width, *height);
            out.push(Quad::fill(area, color(Some(fill), RAISED)).rounded(*radius));
        }
        Item::Text {
            x,
            y,
            text: line,
            size,
            color: ink,
        } => {
            let size = text_size(*size);
            // Text does not start left of the panel: it would be rasterized
            // only to be clipped away.
            let at = (content.x + x.max(0.0), content.y + y + size);
            text.draw(line, at, size, end - at.0, color(ink.as_deref(), TEXT), out);
        }
        Item::Button {
            x,
            y,
            width,
            height,
            label,
            color: fill,
            radius,
            ..
        } => {
            let area = Rect::new(content.x + x, content.y + y, *width, *height);
            let mut background = color(fill.as_deref(), RAISED);
            if lit {
                let alpha = background.a;
                background = background.mix(WHITE, 0.15);
                background.a = alpha;
            }
            out.push(Quad::fill(area, background).rounded(*radius));
            let size = text_size(Some(TEXT_SIZE.min(area.h * 0.6)));
            let left = area.x + ((area.w - text.width(label, size)) / 2.0).max(4.0);
            let at = (left, area.y + (area.h + size * 0.7) / 2.0);
            let room = (area.x + area.w).min(end) - at.0;
            text.draw(label, at, size, room, TEXT, out);
        }
    }
}

/// A scene's `#rrggbb[aa]` color, or `fallback` without one.
fn color(hex: Option<&str>, fallback: Hsla) -> Hsla {
    let Some([r, g, b, a]) = hex.and_then(rgba) else {
        return fallback;
    };
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let l = (max + min) / 2.0;
    let d = max - min;
    if d == 0.0 {
        return Hsla::new(0.0, 0.0, l, a);
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs());
    let h = if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    Hsla::new(h / 6.0, s.min(1.0), l, a)
}
