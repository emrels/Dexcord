//! What is asked of a frame before GPUI makes it, and what is added to it
//! once it is made.

use super::window::{client_size, scale};
use super::{
    retheme, scenes, slot_layout, InsertFn, State, COMPOSERS, COMPOSER_WIDTH, EXTENT, GROUND,
    INSERT, ITEMS, LAYER, MOVING, PAINTED, ROOM, SCENE, STATE, TITLE_BAR, WIDTH,
};
use crate::ui::name_tag;
use crate::ui::quad::{Primitive, Quad, Rect};
use parking_lot::Mutex;
use std::sync::atomic::Ordering::Relaxed;
use std::time::Instant;

/// Ask the frame of `window` about to be drawn for the room plugins' items
/// need.
pub(super) fn begin_slots(window: usize) {
    if let Some(mut state) = STATE.get().and_then(Mutex::try_lock) {
        scenes::refresh(&mut state);
        WIDTH.set(state.slots.width());
        COMPOSER_WIDTH.set(state.composer.width());
        if state.composer.width() == 0.0 {
            COMPOSERS.with(|composers| composers.borrow_mut().clear());
        }
    }
    slot_layout::begin_frame(window, WIDTH.get(), COMPOSER_WIDTH.get());
}

/// Append the menu to the frame just drawn, if it is the main window's.
pub(super) fn paint_frame() {
    let scene = SCENE.load(Relaxed);
    let Some((width, height)) = client_size() else {
        return;
    };
    if scene == 0 || !EXTENT.get().fills(width) {
        return;
    }
    let Some(mut state) = STATE.get().and_then(Mutex::try_lock) else {
        return;
    };

    let now = Instant::now();
    let elapsed = now.duration_since(state.last_frame).as_secs_f32();
    state.last_frame = now;
    // An animation that has just begun has not been running for however long
    // ago the last frame was.
    let longest = if MOVING.load(Relaxed) {
        1.0 / 30.0
    } else {
        1.0 / 240.0
    };
    let moving = state.menu.tick(elapsed.min(longest));
    retheme::reached(state.menu.theme_change().unwrap_or(1.0));

    scenes::refresh(&mut state);
    let State {
        menu,
        panels,
        slots,
        composer,
        popups,
        text,
        ..
    } = &mut *state;
    // The menu is laid out in logical pixels, like the rest of Discord.
    let scale = scale();
    text.set_scale(scale);
    menu.set_viewport(width / scale, height / scale);
    let bar = TITLE_BAR.get();
    menu.set_title_bar(bar.shown());
    // A frame without the bar says nothing about its color: the last stays.
    if let Some(ground) = GROUND.get().color().filter(|_| bar.shown()) {
        menu.set_ground(ground);
    }
    menu.set_reachable(bar.reachable());
    panels.set_viewport(width / scale, height / scale);
    // A frame that reuses the title bar lays nothing out: the room stays.
    if let Some(room) = ROOM.get() {
        slots.place(room);
    }
    slots.set_shown(bar.shown());
    slots.set_reachable(bar.items_reachable());
    ITEMS.set(slots.area());
    // Only the message boxes this frame showed have their items.
    let boxes = COMPOSERS.with(|composers| composers.borrow_mut().finish().to_vec());
    composer.place_all(boxes.iter().map(|shown| (shown.room(), shown.reachable())));
    composer.set_shown(bar.shown());
    let beside = popups.anchor().and_then(|(plugin, button)| {
        slots
            .button(plugin, button)
            .or_else(|| composer.button(plugin, button))
    });
    popups.arrange(beside, (width / scale, height / scale), text);
    let mut quads: Vec<Quad> = Vec::new();
    // The menu goes on top of the plugins' panels.
    panels.paint(text, &mut quads);
    let under = quads.len();
    // Plugins' items are of the title bar, as the closed button is.
    slots.paint(text, &mut quads);
    let ours = quads.len();
    // The items of each message box are on the layer of its own buttons; the
    // ranges end where the next begins.
    let mut beside_boxes = Vec::new();
    for (index, shown) in boxes.iter().enumerate() {
        composer.paint_room(index, text, &mut quads);
        beside_boxes.push((quads.len(), shown.layer()));
    }
    let composed = quads.len();
    // A plugin's menu is over everything but Dexcord's own. Without the bar it
    // hangs from, as in full screen or with no message box, it is closed: an
    // unseen menu must not take input.
    let asking = menu.consent().asking().is_some();
    if asking || !bar.shown() || (popups.hangs_at_box() && boxes.is_empty()) {
        if let Some(closed) = popups.dismiss() {
            scenes::press(closed);
        }
    }
    popups.paint(text, &mut quads);
    // Whose it is that the pointer is on. An open menu says so itself.
    if !menu.is_modal() && !popups.is_open() {
        // A panel lies over the items below it.
        let named = match panels.holds_pointer() {
            true => panels.unnamed_under_pointer(),
            false => composer.under_pointer().or_else(|| slots.under_pointer()),
        };
        if let Some((plugin, of)) = named {
            let view = (width / scale, height / scale);
            name_tag::paint(plugin, of, view, text, &mut quads);
        }
    }
    let popped = quads.len();
    menu.paint(text, &mut quads);
    // The closed button is an item of the title bar; an open menu is on top.
    let layer = bar.layer().filter(|_| menu.is_only_a_button());
    drop(state);

    let mask = Rect::new(0.0, 0.0, width, height);
    // SAFETY: published by `install`.
    let insert: InsertFn = unsafe { std::mem::transmute(INSERT.load(Relaxed)) };
    for (index, quad) in quads.iter().enumerate() {
        LAYER.set(match index {
            _ if index < under => None,
            _ if index < ours => bar.layer(),
            _ if index < composed => beside_boxes
                .iter()
                .find(|(end, _)| index < *end)
                .and_then(|(_, layer)| *layer),
            _ if index < popped => None,
            _ => layer,
        });
        let primitive: Primitive = quad.scaled(scale).to_primitive(mask);
        // SAFETY: `scene` received primitives during this frame and the value
        // has the verified quad layout.
        unsafe { insert(scene, primitive.0.as_ptr()) };
    }
    LAYER.set(None);
    PAINTED.store(true, Relaxed);
    MOVING.store(moving, Relaxed);
}
