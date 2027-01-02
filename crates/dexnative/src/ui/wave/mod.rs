//! The menu's first animation, kept for later use: the panel leaves the title
//! bar button and flies to the middle of the window, a wave sets the window's
//! edges alight, sparks fly as it folds back, and a chime plays.
//!
//! [`flight::Flight`] is the movement and its lights, [`aura::Aura`] the wave
//! and the edges, [`chime`] and `player` the sound. None of it knows the menu:
//! it is given the button, the panel and the clocks. Its host runs `age` on at
//! [`flight::PACE`] while open, and `folding` over [`flight::CLOSE`] seconds.

pub mod aura;
pub mod chime;
pub mod flight;
#[cfg(windows)]
pub mod player;
