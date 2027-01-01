//! The color Discord paints under the button, told from its quads.

use dexnative::ui::ground::Ground;
use dexnative::ui::quad::{Hsla, Quad, Rect};

const WINDOW: Rect = Rect::new(0.0, 0.0, 1920.0, 1032.0);
const AT: (f32, f32) = (1672.0, 17.0);

fn seen(quads: &[Quad]) -> Option<Hsla> {
    let mut ground = Ground::at(AT.0, AT.1);
    for quad in quads {
        let bytes = quad.to_primitive(WINDOW).0;
        let word = |at: usize| [bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]];
        ground.observe(
            u32::from_le_bytes(word(0)),
            |at| f32::from_le_bytes(word(at)),
            |color| color,
        );
    }
    ground.color()
}

fn close(a: Hsla, b: Hsla) -> bool {
    let (a, b) = (a.to_rgb(), b.to_rgb());
    a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.004)
}

#[test]
fn the_last_opaque_quad_over_the_point_is_what_is_seen() {
    let back = Hsla::new(0.7, 0.35, 0.07, 1.0);
    let bar = Hsla::new(0.68, 0.47, 0.16, 1.0);
    let elsewhere = Hsla::new(0.0, 1.0, 0.5, 1.0);
    let quads = [
        Quad::fill(WINDOW, back),
        Quad::fill(WINDOW, bar),
        Quad::fill(Rect::new(0.0, 40.0, 1920.0, 900.0), elsewhere),
        Quad::fill(WINDOW, elsewhere).clipped(Rect::new(0.0, 0.0, 100.0, 34.0)),
    ];

    assert!(close(seen(&quads).unwrap(), bar));
}

#[test]
fn a_faint_wash_is_blended_over_what_is_under_it() {
    let white = Hsla::new(0.0, 0.0, 1.0, 1.0);
    let quads = [
        Quad::fill(WINDOW, Hsla::new(0.0, 0.0, 0.0, 1.0)),
        Quad::fill(WINDOW, white.fade(0.25)),
    ];

    assert!(close(seen(&quads).unwrap(), Hsla::new(0.0, 0.0, 0.25, 1.0)));
}

#[test]
fn too_little_cover_says_nothing() {
    let wash = Quad::fill(WINDOW, Hsla::new(0.0, 0.0, 1.0, 0.3));

    assert_eq!(seen(&[]), None);
    assert_eq!(seen(&[wash]), None);
}

// What Phoenix painted under the button with a gradient theme, 2027-01-02.
#[test]
fn a_gradient_gives_the_one_color_it_has_at_the_point() {
    let base = Hsla::new(0.681, 0.474, 0.161, 1.0);
    let dark = Hsla::new(0.72, 0.745, 0.032, 1.0);
    let clear = Hsla { a: 0.0, ..dark };
    let solid = Quad::fill(WINDOW, base).to_primitive(WINDOW).0;
    let mut wash = Quad::fill(WINDOW, clear)
        .gradient(30.99, clear, dark)
        .to_primitive(WINDOW)
        .0;
    // The stops as Discord set them.
    wash[0x5c..0x60].copy_from_slice(&0.0719f32.to_le_bytes());
    wash[0x70..0x74].copy_from_slice(&0.6315f32.to_le_bytes());
    let at = |x, y| {
        let mut ground = Ground::at(x, y);
        for bytes in [solid, wash] {
            let word = |at: usize| [bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]];
            ground.observe(3, |at| f32::from_le_bytes(word(at)), |color| color);
        }
        ground.color().unwrap()
    };

    // At the top right the gradient has long reached its dark end; lower left
    // it has not begun.
    assert!(close(at(AT.0, AT.1), dark));
    assert!(close(at(200.0, 900.0), base));
}
