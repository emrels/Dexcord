//! Color themes applied to the quads Discord draws.

use super::palette::{bounce, hue_between, BLURPLE};
use super::quad::Hsla;
use serde::Deserialize;
use std::path::Path;

/// Bytes of a primitive that a quad defines.
pub const QUAD_SIZE: usize = 0xA8;

const QUAD_TAG: u32 = 3;
const SOLID: u32 = 0;
/// A tint must stay this unsaturated, so that a tinted surface is never taken
/// for an accent when its color is mapped again.
const MAX_SURFACE_SATURATION: f32 = 0.45;
/// Dark colors up to this colorfulness are surfaces. Saturation alone says
/// little here: Discord's near-black blues are 35-50% saturated.
const MAX_SURFACE_CHROMA: f32 = 0.22;
/// Largest corner radius a theme can ask for, in logical pixels.
const MAX_RADIUS: f32 = 32.0;
/// A radius this close to half the shorter side makes a circle or a pill.
const ROUND_SLACK: f32 = 0.5;

/// Hue of Discord's own surfaces.
const SURFACE_HUE: f32 = 0.68;

/// The tone given to Discord's dark, greyish surfaces.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct Tint {
    pub hue: f32,
    pub saturation: f32,
}

/// Replacement tones; lightness and alpha are always Discord's own, so
/// contrast is kept. Hues and saturations are in `0.0..=1.0`.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Theme {
    pub name: String,
    #[serde(default)]
    pub surface: Option<Tint>,
    /// Hue replacing Discord's blurple.
    #[serde(default)]
    pub accent: Option<f32>,
    /// Corner radius of Discord's rounded rectangles, in logical pixels.
    /// Square corners stay square, circles and pills stay round.
    #[serde(default)]
    pub radius: Option<f32>,
}

impl Theme {
    fn built_in(name: &str, surface: Option<(f32, f32)>, accent: Option<f32>) -> Self {
        Self {
            name: name.to_string(),
            surface: surface.map(|(hue, saturation)| Tint { hue, saturation }),
            accent,
            radius: None,
        }
    }

    /// What Discord is drawn with `done` of the way through a change from this
    /// theme to `to`: straight to the new colors, past them and back.
    pub fn toward(&self, to: &Self, done: f32) -> Self {
        if done >= 1.0 {
            return to.clone();
        }
        let t = bounce(done);
        // Discord's own surfaces, near-black blues, and its blurple, for a
        // theme that leaves them.
        let own = Tint {
            hue: SURFACE_HUE,
            saturation: MAX_SURFACE_SATURATION,
        };
        let surface = self.surface.or(to.surface).map(|_| {
            let (old, new) = (self.surface.unwrap_or(own), to.surface.unwrap_or(own));
            let saturation = old.saturation + (new.saturation - old.saturation) * t;
            Tint {
                hue: hue_between(old.hue, new.hue, t),
                saturation: saturation.clamp(0.0, MAX_SURFACE_SATURATION),
            }
        });
        let accent = self.accent.or(to.accent).map(|_| {
            hue_between(
                self.accent.unwrap_or(BLURPLE),
                to.accent.unwrap_or(BLURPLE),
                t,
            )
        });
        Self {
            name: to.name.clone(),
            surface,
            accent,
            radius: to.radius,
        }
    }

    /// Map one color. Applying it to its own result changes nothing, which
    /// matters because GPUI replays cached primitives through the same path.
    pub fn recolor(&self, color: Hsla) -> Hsla {
        let chroma = color.s * (1.0 - (2.0 * color.l - 1.0).abs());
        if chroma <= MAX_SURFACE_CHROMA && color.l < 0.45 {
            if let Some(tint) = self.surface {
                return Hsla {
                    h: tint.hue.clamp(0.0, 1.0),
                    s: tint.saturation.clamp(0.0, MAX_SURFACE_SATURATION),
                    ..color
                };
            }
        }
        let blurple =
            color.s >= 0.5 && (0.58..=0.70).contains(&color.h) && (0.35..=0.8).contains(&color.l);
        match self.accent {
            Some(hue) if blurple => Hsla {
                h: hue.clamp(0.0, 1.0),
                ..color
            },
            _ => color,
        }
    }

    /// Whether this theme changes anything Discord draws.
    pub fn changes_anything(&self) -> bool {
        self.surface.is_some() || self.accent.is_some() || self.radius.is_some()
    }

    /// Restyle an encoded primitive in place if it is a quad, drawn at `scale`
    /// device pixels per logical pixel. Like [`Self::recolor`], applying it to
    /// its own result changes nothing.
    pub fn apply(&self, quad: &mut [u8; QUAD_SIZE], scale: f32) {
        let word = |quad: &[u8; QUAD_SIZE], at: usize| {
            u32::from_le_bytes([quad[at], quad[at + 1], quad[at + 2], quad[at + 3]])
        };
        if word(quad, 0) != QUAD_TAG {
            return;
        }
        self.reshape(quad, scale);
        // Gradients and patterns keep their colors.
        let solid = word(quad, 0x30) == SOLID;
        for at in [solid.then_some(0x38), Some(0x78)].into_iter().flatten() {
            let get = |offset: usize| f32::from_bits(word(quad, at + offset));
            let color = self.recolor(Hsla::new(get(0), get(4), get(8), get(12)));
            for (index, value) in [color.h, color.s].into_iter().enumerate() {
                let start = at + index * 4;
                quad[start..start + 4].copy_from_slice(&value.to_le_bytes());
            }
        }
    }

    /// Give the rounded corners of a quad the theme's radius.
    fn reshape(&self, quad: &mut [u8; QUAD_SIZE], scale: f32) {
        let Some(radius) = self.radius.filter(|radius| radius.is_finite()) else {
            return;
        };
        let target = radius.clamp(0.0, MAX_RADIUS) * scale;
        let get = |quad: &[u8; QUAD_SIZE], at: usize| {
            f32::from_le_bytes([quad[at], quad[at + 1], quad[at + 2], quad[at + 3]])
        };
        // Bounds are at 0x10, the radius of each corner from 0x88 on.
        let round = get(quad, 0x18).min(get(quad, 0x1c)) / 2.0;
        for at in [0x88, 0x8c, 0x90, 0x94] {
            let corner = get(quad, at);
            if corner > 0.0 && corner < round - ROUND_SLACK {
                quad[at..at + 4].copy_from_slice(&target.min(round).to_le_bytes());
            }
        }
    }
}

fn read_theme(path: &Path) -> std::io::Result<Theme> {
    let bytes = std::fs::read(path)?;
    // Windows editors often start UTF-8 files with a byte order mark.
    let json = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
    Ok(serde_json::from_slice(json)?)
}

/// The built-in themes, the first of which changes nothing, followed by the
/// `*.json` themes in `dir`. Files that cannot be read as a theme are skipped.
pub fn load_themes(dir: &Path) -> Vec<Theme> {
    let mut themes = vec![
        Theme::built_in("Default", None, None),
        Theme::built_in("Midnight", Some((0.60, 0.45)), Some(0.58)),
        Theme::built_in("Forest", Some((0.40, 0.30)), Some(0.40)),
        Theme::built_in("Rose", Some((0.93, 0.30)), Some(0.93)),
        Theme::built_in("Amber", Some((0.08, 0.30)), Some(0.08)),
    ];
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .collect();
    files.sort();
    for path in files {
        match read_theme(&path) {
            Ok(theme) if themes.iter().all(|t| t.name != theme.name) => themes.push(theme),
            Ok(theme) => tracing::warn!("Skipping second theme named '{}'", theme.name),
            Err(e) => tracing::warn!("Skipping theme file {}: {e}", path.display()),
        }
    }
    themes
}
