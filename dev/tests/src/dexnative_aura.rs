//! The light around the menu: the wave and the window's edges.

use crate::dexnative_menu::{HEIGHT, WIDTH};
use dexnative::ui::palette::Palette;
use dexnative::ui::quad::{Quad, Rect};
use dexnative::ui::wave::aura::Aura;

#[test]
fn edges_light_up_only_once_the_wave_reaches_them() {
    // Lights of the window border on its right and on its left edge.
    let lit = |age: f32| {
        let mut quads = Vec::new();
        Aura {
            size: (WIDTH, HEIGHT),
            origin: (WIDTH - 230.0, 17.0),
            palette: Palette::default(),
            age,
            flow: 0.0,
            strength: 1.0,
            folding: 0.0,
        }
        .paint(&mut quads);
        let at = |x: f32| {
            quads
                .iter()
                .filter(|q| q.blur == Some(8.0))
                .filter(|q| (q.bounds.x + q.bounds.w / 2.0 - x).abs() < 1.0)
                .count()
        };
        (at(WIDTH), at(0.0))
    };

    let (right, left) = lit(0.25);
    assert!(right > 0 && left == 0, "{right} {left}");
    let (right, left) = lit(2.0);
    assert!(right > 0 && left > 0);
}

#[test]
fn the_wave_has_no_bright_front_of_its_own() {
    // Lights away from the window's edges, opening or closing.
    let inside = |q: &&Quad| {
        let (x, y) = (q.bounds.x + q.bounds.w / 2.0, q.bounds.y + q.bounds.h / 2.0);
        let central = x > 100.0 && x < WIDTH - 100.0 && y > 100.0 && y < HEIGHT - 100.0;
        // Tiles of the wash have a gradient of their own.
        q.gradient.is_none() && q.bounds.w < 200.0 && central
    };
    for (age, folding) in [(0.4, 0.0), (3.0, 0.4)] {
        let mut quads = Vec::new();
        Aura {
            size: (WIDTH, HEIGHT),
            origin: (WIDTH - 230.0, 17.0),
            palette: Palette::default(),
            age,
            flow: 0.0,
            strength: 1.0,
            folding,
        }
        .paint(&mut quads);
        assert_eq!(quads.iter().filter(inside).count(), 0, "{age} {folding}");
    }
}

/// The tiles the wave is painted with, `age` and `folding` into the animation.
fn wave(age: f32, folding: f32) -> Vec<Quad> {
    let mut quads = Vec::new();
    Aura {
        size: (WIDTH, HEIGHT),
        origin: ORIGIN,
        palette: Palette::default(),
        age,
        flow: 0.0,
        strength: 1.0,
        folding,
    }
    .paint(&mut quads);
    quads
        .into_iter()
        .filter(|q| q.gradient.is_some() && q.clip.is_some())
        .collect()
}

const ORIGIN: (f32, f32) = (WIDTH - 230.0, 17.0);

/// The wave's color at a point, shaded as GPUI shades a square: across its
/// side, whatever the angle.
fn shade(tiles: &[Quad], x: f32, y: f32) -> (f32, f32) {
    let Some(tile) = tiles.iter().find(|q| {
        let clip = q.clip.expect("a tile");
        x >= clip.x && x < clip.x + clip.w && y >= clip.y && y < clip.y + clip.h
    }) else {
        return (0.0, 0.0);
    };
    let gradient = tile.gradient.expect("a tile");
    let (sin, cos) = gradient.angle.to_radians().sin_cos();
    let dx = x - tile.bounds.x - tile.bounds.w / 2.0;
    let dy = y - tile.bounds.y - tile.bounds.h / 2.0;
    let t = ((dx * sin - dy * cos) / tile.bounds.w + 0.5).clamp(0.0, 1.0);
    let alpha = gradient.from.a + (gradient.to.a - gradient.from.a) * t;
    let hue = gradient.from.h + (gradient.to.h - gradient.from.h) * t;
    (alpha, hue)
}

#[test]
fn the_wave_fades_from_its_front_back_to_the_button() {
    let tiles = wave(0.6, 0.0);
    // Along a ray from the button into the window.
    let ray: Vec<(f32, f32)> = (0..300)
        .map(|step| step as f32 * 6.0)
        .map(|d| shade(&tiles, ORIGIN.0 - 0.8 * d, ORIGIN.1 + 0.6 * d))
        .collect();
    let peak = (0..ray.len())
        .max_by(|a, b| ray[*a].0.total_cmp(&ray[*b].0))
        .expect("no wave");
    let front = ray.iter().rposition(|s| s.0 > 0.001).expect("no wave");

    assert!(ray[peak].0 > 0.1, "{}", ray[peak].0);
    assert!(front > peak + 8, "a lit line leads the wave");
    assert!(
        ray[front].0 < ray[peak].0 / 4.0,
        "a lit line leads the wave"
    );
    // Falls off towards the button, with no steps where tiles meet.
    assert!(ray[..peak].windows(2).all(|w| w[1].0 >= w[0].0 - 0.01));
    assert!(ray.windows(2).all(|w| (w[1].0 - w[0].0).abs() < 0.04));
    assert!(ray[peak / 3].0 < ray[peak].0 / 2.0);
    assert_ne!(ray[peak].1, ray[peak / 2].1);
}

#[test]
fn the_wave_paints_no_pixel_twice() {
    // Closing while the wave is still on its way out, too.
    let early = [(0.5, 0.1), (0.7, 0.2), (1.0, 0.15)];
    let steady = [(0.2, 0.0), (0.6, 0.0), (1.2, 0.0), (5.0, 0.3)];
    for (age, folding) in steady.into_iter().chain(early) {
        let tiles = wave(age, folding);
        let cut: Vec<Rect> = tiles.iter().filter_map(|q| q.clip).collect();
        for (index, a) in cut.iter().enumerate() {
            assert!(cut[index + 1..]
                .iter()
                .all(|b| (a.x, a.y) != (b.x, b.y) && a.w == 32.0 && b.h == 32.0));
        }
        let area: f32 = cut.iter().map(|c| c.w * c.h).sum();
        assert!(!cut.is_empty() && area < WIDTH * HEIGHT * 1.1, "{area}");
    }
}

#[test]
fn the_wave_comes_back_as_the_menu_closes() {
    let farthest = |folding: f32| {
        wave(5.0, folding)
            .iter()
            .filter_map(|q| q.clip)
            .map(|c| (c.x - ORIGIN.0).hypot(c.y - ORIGIN.1))
            .fold(0.0, f32::max)
    };

    assert_eq!(farthest(0.0), 0.0, "the open menu keeps no wave");
    assert!(farthest(0.25) > farthest(0.5) && farthest(0.5) > 0.0);
    assert_eq!(farthest(1.0), 0.0);
}
