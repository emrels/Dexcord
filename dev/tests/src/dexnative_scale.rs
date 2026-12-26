//! The menu on monitors where a logical pixel is more than one device pixel.

use dexnative::ui::menu::Menu;
use dexnative::ui::quad::{Hsla, Quad, Rect};
use dexnative::ui::text::TextPainter;
use dexnative::ui::titlebar::TitleBar;

const WHITE: Hsla = Hsla::new(0.0, 0.0, 1.0, 1.0);

fn painter(scale: f32) -> TextPainter {
    let font = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf").unwrap();
    let mut text = TextPainter::new(&font).unwrap();
    text.set_scale(scale);
    text
}

fn whole(value: f32) -> bool {
    (value - value.round()).abs() < 0.001
}

#[test]
fn every_length_of_a_quad_is_scaled() {
    let area = Rect::new(2.0, 4.0, 10.0, 20.0);
    let quad = Quad::glow(area, WHITE, 3.0)
        .rounded(5.0)
        .bordered(1.0, WHITE)
        .clipped(area)
        .scaled(2.0);

    assert_eq!(quad.bounds, Rect::new(4.0, 8.0, 20.0, 40.0));
    assert_eq!(quad.clip, Some(quad.bounds));
    assert_eq!(quad.radius, 10.0);
    assert_eq!(quad.border_width, 2.0);
    assert_eq!(quad.blur, Some(6.0));
}

#[test]
fn text_is_rasterized_for_device_pixels() {
    let scale = 1.5;
    let mut logical = Vec::new();
    painter(1.0).draw("Dexcord", (10.0, 30.0), 14.0, 500.0, WHITE, &mut logical);
    let mut sharp = Vec::new();
    painter(scale).draw("Dexcord", (10.0, 30.0), 14.0, 500.0, WHITE, &mut sharp);

    // Every run lands on whole device pixels, one row high.
    for quad in sharp.iter().map(|quad| quad.scaled(scale)) {
        let b = quad.bounds;
        assert!(whole(b.x) && whole(b.y) && whole(b.w), "{b:?}");
        assert!((b.h - 1.0).abs() < 0.001, "{b:?}");
    }
    // More rows of pixels than at 100%, over about the same logical area.
    let rows = |quads: &[Quad]| {
        let mut rows: Vec<i32> = quads.iter().map(|q| (q.bounds.y * 96.0) as i32).collect();
        rows.sort_unstable();
        rows.dedup();
        rows.len()
    };
    assert!(rows(&sharp) > rows(&logical));
    let right = |quads: &[Quad]| {
        quads
            .iter()
            .map(|q| q.bounds.x + q.bounds.w)
            .fold(0.0, f32::max)
    };
    assert!((right(&sharp) - right(&logical)).abs() < 3.0);
}

#[test]
fn text_width_does_not_depend_on_the_scale() {
    let width = painter(1.0).width("Dexcord", 14.0);

    assert_eq!(painter(2.0).width("Dexcord", 14.0), width);
}

/// The window buttons and a dialog backdrop of a window at `scale`.
fn bar_at(scale: f32, looking_at: f32) -> TitleBar {
    let width = 1264.0 * scale;
    let button = Menu::button_in(width / looking_at).scaled(looking_at);
    let mut bar = TitleBar::new(width, button).with_scale(looking_at);
    let icon = [1242.0, 10.0, 12.0, 12.0].map(|v| v * scale);
    bar.observe(6, 1, |at| match at {
        0x30 => icon[0],
        0x34 => icon[1],
        0x38 => icon[2],
        0x3c => icon[3],
        _ => 0.0,
    });
    bar
}

#[test]
fn the_title_bar_is_found_at_the_monitor_s_scale() {
    for scale in [1.0, 1.25, 1.5, 2.0, 3.0] {
        assert!(bar_at(scale, scale).shown(), "{scale}");
    }
    // The sizes looked for at 100% no longer fit a 300% title bar.
    assert!(!bar_at(3.0, 1.0).shown());
}
