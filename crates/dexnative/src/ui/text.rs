//! Text drawn as quads: glyphs are rasterized here and emitted as blocks of
//! equal coverage, so no access to GPUI's text system or glyph atlas is needed.

use super::brush::{self, BRUSH};
use super::quad::{Hsla, Quad, Rect};
use dexcore::{DexError, DexResult};
use fontdue::{Font, FontSettings};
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
    /// From the pen to its left edge, and from the baseline to its bottom.
    left: i32,
    bottom: i32,
    height: usize,
    advance: f32,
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
            .filter_map(|character| match character {
                BRUSH => Some(size),
                _ => Some(
                    self.font_of(character)?
                        .metrics(character, size)
                        .advance_width,
                ),
            })
            .sum()
    }

    /// The font that has `character`, if any of them does.
    fn font_of(&self, character: char) -> Option<&Font> {
        match ICONS.contains(&character) {
            true => self.icons.as_ref(),
            false => Some(&self.font),
        }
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
            let key = (character, pixels.to_bits());
            if !self.cache.contains_key(&key) {
                let glyph = match character {
                    BRUSH => drawn(pixels),
                    _ => match self.font_of(character) {
                        Some(font) => rasterize(font, character, pixels),
                        None => continue,
                    },
                };
                self.cache.insert(key, glyph);
            }
            let glyph = &self.cache[&key];
            let advance = glyph.advance / scale;
            if pen + advance - x > max_width {
                break;
            }

            // Placed on whole device pixels, then expressed in logical ones.
            let left = (pen * scale + glyph.left as f32).round();
            let top = (baseline * scale).round() - (glyph.height as i32 + glyph.bottom) as f32;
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
    Glyph {
        left: metrics.xmin,
        bottom: metrics.ymin,
        height: metrics.height,
        advance: metrics.advance_width,
        runs: runs_of(&coverage, metrics.width),
    }
}

/// The brush, filling the square of the size it is asked in.
fn drawn(size: f32) -> Glyph {
    let side = size.round().max(1.0) as usize;
    Glyph {
        left: 0,
        bottom: 0,
        height: side,
        advance: size,
        runs: runs_of(&brush::coverage(side), side),
    }
}

/// The blocks of equal coverage of an image `width` pixels wide.
fn runs_of(coverage: &[u8], width: usize) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    for (y, row) in coverage.chunks(width.max(1)).enumerate() {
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
    runs
}

fn quantize(coverage: u8) -> u8 {
    ((u16::from(coverage) * ALPHA_STEPS + 127) / 255) as u8
}
