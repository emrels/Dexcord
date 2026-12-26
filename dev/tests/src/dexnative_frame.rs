//! Which frames the menu is painted into.

use dexnative::ui::frame::FrameExtent;

/// A primitive whose words at the quad's content mask are `x` and `w`.
fn observe(extent: &mut FrameExtent, kind: u32, x: f32, w: f32) {
    extent.observe(kind, |at| match at {
        0x20 => x,
        0x28 => w,
        _ => 0.0,
    });
}

#[test]
fn a_frame_fills_the_window_its_quads_span() {
    let mut extent = FrameExtent::default();
    observe(&mut extent, 3, 0.0, 1920.0);
    observe(&mut extent, 3, 300.0, 200.0);

    assert!(extent.fills(1920.0));
    assert!(!extent.fills(2560.0));
}

#[test]
fn other_primitives_do_not_widen_the_frame() {
    let mut extent = FrameExtent::default();
    observe(&mut extent, 3, 0.0, 1920.0);
    // Seen live: a primitive of another kind holds a pointer where a quad has
    // its mask, which reads as an enormous number.
    observe(&mut extent, 0, 5.45e16, 0.0);

    assert!(extent.fills(1920.0));
}

#[test]
fn an_unclipped_quad_does_not_hide_the_window() {
    let mut extent = FrameExtent::default();
    observe(&mut extent, 3, 0.0, 1920.0);
    // Seen live while switching channels and opening a stream.
    observe(&mut extent, 3, 0.0, 1_000_000.0);

    assert!(extent.fills(1920.0));
}
