//! The menu's synthesized chime and when it asks for it.

use dexnative::ui::menu::{Menu, MenuAction};
use dexnative::ui::sound::{wav, RATE};

/// Left and right samples, as fractions of full scale.
fn samples() -> Vec<[f32; 2]> {
    let bytes = wav();
    let value = |b: &[u8]| f32::from(i16::from_le_bytes([b[0], b[1]])) / f32::from(i16::MAX);
    bytes[44..]
        .chunks_exact(4)
        .map(|f| [value(&f[0..2]), value(&f[2..4])])
        .collect()
}

/// Loudness of each tenth of a second.
fn envelope() -> Vec<f32> {
    samples()
        .chunks(RATE as usize / 10)
        .map(|c| (c.iter().flatten().map(|s| s * s).sum::<f32>() / (2 * c.len()) as f32).sqrt())
        .collect()
}

#[test]
fn chime_is_a_well_formed_stereo_wav_file() {
    let bytes = wav();
    let number = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());

    assert_eq!(&bytes[..4], b"RIFF");
    assert_eq!(&bytes[8..16], b"WAVEfmt ");
    assert_eq!(number(4) as usize, bytes.len() - 8);
    assert_eq!(number(24), RATE);
    assert_eq!(number(40) as usize, bytes.len() - 44);
}

#[test]
fn chime_is_gentle_and_free_of_clicks() {
    let frames = samples();
    let peak = |f: &[[f32; 2]]| f.iter().flatten().fold(0.0f32, |m, s| m.max(s.abs()));

    assert!(peak(&frames) > 0.35 && peak(&frames) <= 0.45);
    assert!(peak(&frames[..1]) < 0.001);
    assert!(peak(&frames[frames.len() - 1..]) < 0.001);
}

#[test]
fn chime_is_one_strike_with_a_tail_that_never_cuts_off() {
    let envelope = envelope();
    let top = envelope.iter().copied().fold(0.0f32, f32::max);
    let loudest = envelope.iter().position(|level| *level == top).unwrap();

    // It strikes within the first moments and is over with the animation.
    assert!((1..5).contains(&loudest), "peak at {loudest}");
    assert!((11..=13).contains(&envelope.len()));
    // No second hit and, while clearly audible, no sudden drop.
    for pair in envelope[loudest..].windows(2) {
        assert!(pair[1] < pair[0] * 1.15, "rises again: {pair:?}");
        assert!(
            pair[0] < top * 0.15 || pair[1] > pair[0] * 0.4,
            "cut: {pair:?}"
        );
    }
}

#[test]
fn the_menu_chimes_only_when_it_opens() {
    let mut menu = Menu::new(Vec::new());
    menu.set_viewport(1920.0, 1080.0);
    let button = menu.button_rect();

    menu.click(button.x + 1.0, button.y + 1.0);
    assert!(menu.take_chime());
    assert!(!menu.take_chime());

    menu.close();
    assert!(!menu.take_chime());
}

#[test]
fn a_muted_menu_stays_silent_until_switched_on() {
    let mut menu = Menu::new(Vec::new()).with_sound(false);
    menu.set_viewport(1920.0, 1080.0);
    let button = menu.button_rect();

    menu.click(button.x + 1.0, button.y + 1.0);
    assert!(!menu.take_chime());

    let switch = menu.sound_rect(menu.panel_rect());
    let action = menu.click(switch.x + 1.0, switch.y + 1.0);

    assert_eq!(action, Some(MenuAction::SetSound(true)));
    assert!(!menu.take_chime());
    menu.click(button.x + 1.0, button.y + 1.0);
    menu.click(button.x + 1.0, button.y + 1.0);
    assert!(menu.take_chime());
}

/// Writes the chime to `DEXCORD_SOUND_DIR` for listening.
#[test]
#[ignore = "manual preview helper"]
fn dump_sounds() {
    let dir = std::path::PathBuf::from(std::env::var("DEXCORD_SOUND_DIR").unwrap());
    std::fs::write(dir.join("dexcord-chime.wav"), wav()).unwrap();
}
