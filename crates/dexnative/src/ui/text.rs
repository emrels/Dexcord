//! Text drawn as quads: glyphs are rasterized here and emitted as blocks of
//! equal coverage, so no access to GPUI's text system or glyph atlas is needed.

use super::quad::{Hsla, Quad, Rect};
use dexcore::{DexError, DexResult};
use fontdue::{Font, FontSettings, Metrics};
use std::collections::HashMap;

/// Most glyphs kept rasterized; past it they are all made again as needed.
const CACHED: usize = 4096;
/// Coverage is rounded to this many steps so neighbouring pixels merge.
const ALPHA_STEPS: u16 = 8;

/// A block of equally covered pixels, relative to the glyph's top-left.
struct Run {
    x: u16,
    y: u16,
    width: u16,
    height: u16,
    step: u8,
}

struct Glyph {
    metrics: Metrics,
    runs: Vec<Run>,
}

/// Where icon fonts keep their glyphs.
const ICONS: std::ops::RangeInclusive<char> = '\u{e000}'..='\u{f8ff}';

/// Rasterizes a font, and one of icons beside it, and caches the runs of every
/// glyph it has drawn.
///
/// Sizes and positions are logical pixels; glyphs are rasterized for the
/// device pixels they end up on.
pub struct TextPainter {
    font: Font,
    icons: Option<Font>,
    cache: HashMap<(char, u32), Glyph>,
    scale: f32,
}

impl TextPainter {
    pub fn new(font_bytes: &[u8]) -> DexResult<Self> {
        let font = Font::from_bytes(font_bytes, FontSettings::default())
            .map_err(|reason| DexError::config(format!("Unusable UI font: {reason}")))?;
        Ok(Self {
            font,
            icons: None,
            cache: HashMap::new(),
            scale: 1.0,
        })
    }

    /// Draw the characters of the private use area with this font of icons.
    /// Without one they are left out.
    pub fn with_icons(mut self, font_bytes: &[u8]) -> DexResult<Self> {
        let font = Font::from_bytes(font_bytes, FontSettings::default())
            .map_err(|reason| DexError::config(format!("Unusable icon font: {reason}")))?;
        self.icons = Some(font);
        self.cache.clear();
        Ok(self)
    }

    /// The font that has `character`, if any of them does.
    fn font_of(&self, character: char) -> Option<&Font> {
        match ICONS.contains(&character) {
            true => self.icons.as_ref(),
            false => Some(&self.font),
        }
    }

    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// Set how many device pixels one logical pixel covers.
    pub fn set_scale(&mut self, scale: f32) {
        self.scale = scale;
    }

    /// Advance width of `text` at `size` pixels.
    pub fn width(&self, text: &str, size: f32) -> f32 {
        text.chars()
            .filter_map(|c| Some(self.font_of(c)?.metrics(c, size).advance_width))
            .sum()
    }

    /// Draw `text` with its baseline at `baseline`, stopping before `max_width`.
    pub fn draw(
        &mut self,
        text: &str,
        (x, baseline): (f32, f32),
        size: f32,
        max_width: f32,
        color: Hsla,
        out: &mut Vec<Quad>,
    ) {
        let scale = self.scale;
        let pixels = size * scale;
        let mut pen = x;
        for character in text.chars() {
            if self.cache.len() >= CACHED {
                self.cache.clear();
            }
            let font = match ICONS.contains(&character) {
                true => self.icons.as_ref(),
                false => Some(&self.font),
            };
            let Some(font) = font else {
                continue;
            };
            let glyph = self
                .cache
                .entry((character, pixels.to_bits()))
                .or_insert_with(|| rasterize(font, character, pixels));
            let advance = glyph.metrics.advance_width / scale;
            if pen + advance - x > max_width {
                break;
            }

            // Placed on whole device pixels, then expressed in logical ones.
            let left = (pen * scale + glyph.metrics.xmin as f32).round();
            let top = (baseline * scale).round()
                - (glyph.metrics.height as i32 + glyph.metrics.ymin) as f32;
            for run in &glyph.runs {
                out.push(Quad::fill(
                    Rect::new(
                        (left + f32::from(run.x)) / scale,
                        (top + f32::from(run.y)) / scale,
                        f32::from(run.width) / scale,
                        f32::from(run.height) / scale,
                    ),
                    color.fade(f32::from(run.step) / f32::from(ALPHA_STEPS)),
                ));
            }
            pen += advance;
        }
    }
}

fn rasterize(font: &Font, character: char, size: f32) -> Glyph {
    let (metrics, coverage) = font.rasterize(character, size);
    let mut runs: Vec<Run> = Vec::new();
    for (y, row) in coverage.chunks(metrics.width.max(1)).enumerate() {
        let mut x = 0;
        while x < row.len() {
            let step = quantize(row[x]);
            let width = row[x..]
                .iter()
                .take_while(|c| quantize(**c) == step)
                .count();
            if step > 0 {
                let (x, y, width) = (x as u16, y as u16, width as u16);
                // The same run as in the row above makes that block taller:
                // fewer quads for GPUI, mostly in upright strokes.
                let above = runs.iter_mut().rev().find(|run| {
                    run.x == x && run.width == width && run.step == step && run.y + run.height == y
                });
                match above {
                    Some(run) => run.height += 1,
                    None => runs.push(Run {
                        x,
                        y,
                        width,
                        height: 1,
                        step,
                    }),
                }
            }
            x += width;
        }
    }
    Glyph { metrics, runs }
}

fn quantize(coverage: u8) -> u8 {
    ((u16::from(coverage) * ALPHA_STEPS + 127) / 255) as u8
}
