//! A paintbrush drawn in the manner of the system's line icons, which have
//! none on its own.

/// The character that stands for it in text.
pub(super) const BRUSH: char = '\u{f8f0}';

/// The box it is drawn in, and the width of its lines in it.
const BOX: f32 = 16.0;
const LINE: f32 = 1.0;
/// Its outline, tip first, as how far along the brush and how far to either
/// side of the middle.
const SIDE: [(f32, f32); 10] = [
    (0.0, 0.0),
    (1.2, 1.3),
    (2.6, 2.3),
    (4.2, 2.5),
    (6.0, 1.8),
    (8.6, 1.8),
    (8.6, 0.9),
    (16.4, 1.4),
    (17.6, 1.0),
    (18.0, 0.0),
];
/// Where the metal band holding the hairs begins and ends.
const BAND: [f32; 2] = [6.0, 8.6];
/// Samples each way of a pixel.
const SAMPLES: usize = 4;

/// The point `along` the brush and `aside` of its middle: it lies from the
/// bottom left to the top right.
fn point(along: f32, aside: f32) -> (f32, f32) {
    let half = std::f32::consts::FRAC_1_SQRT_2;
    (1.7 + (along + aside) * half, 14.3 + (aside - along) * half)
}

fn lines() -> Vec<[(f32, f32); 2]> {
    let mut lines = Vec::new();
    for turn in [1.0, -1.0] {
        let outline = SIDE.map(|(along, aside)| point(along, aside * turn));
        lines.extend(outline.windows(2).map(|ends| [ends[0], ends[1]]));
    }
    lines.extend(BAND.map(|along| [point(along, 1.8), point(along, -1.8)]));
    lines
}

fn distance((px, py): (f32, f32), [(ax, ay), (bx, by)]: [(f32, f32); 2]) -> f32 {
    let (dx, dy) = (bx - ax, by - ay);
    let length = dx * dx + dy * dy;
    let along = if length > 0.0 {
        (((px - ax) * dx + (py - ay) * dy) / length).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (px - ax - along * dx).hypot(py - ay - along * dy)
}

/// How much of each pixel of a square `side` pixels wide the brush covers,
/// row by row.
pub(super) fn coverage(side: usize) -> Vec<u8> {
    let lines = lines();
    let unit = BOX / side as f32;
    let inside = |x: f32, y: f32| {
        let at = (x * unit, y * unit);
        lines.iter().any(|line| distance(at, *line) <= LINE / 2.0)
    };
    let step = |i: usize| (i as f32 + 0.5) / SAMPLES as f32;
    (0..side * side)
        .map(|pixel| {
            let (x, y) = ((pixel % side) as f32, (pixel / side) as f32);
            let hit = (0..SAMPLES * SAMPLES)
                .filter(|i| inside(x + step(i % SAMPLES), y + step(i / SAMPLES)))
                .count();
            (hit * 255 / (SAMPLES * SAMPLES)) as u8
        })
        .collect()
}
