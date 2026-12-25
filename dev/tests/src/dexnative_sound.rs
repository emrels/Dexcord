//! The menu's synthesized sounds and when it asks for them.

use dexnative::ui::menu::{Menu, MenuAction};
use dexnative::ui::sound::{wav, Cue, RATE};

/// Left and right samples of a cue, as fractions of full scale.
fn samples(cue: Cue) -> Vec<[f32; 2]> {
    let bytes = wav(cue);
    let value = |b: &[u8]| f32::from(i16::from_le_bytes([b[0], b[1]])) / f32::from(i16::MAX);
    bytes[44..]
        .chunks_exact(4)
        .map(|f| [value(&f[0..2]), value(&f[2..4])])
        .collect()
}

fn peak(frames: &[[f32; 2]]) -> f32 {
    frames.iter().flatten().fold(0.0, |m, s| m.max(s.abs()))
}

fn energy(frames: &[[f32; 2]], side: usize) -> f32 {
    frames.iter().map(|f| f[side] * f[side]).sum()
}

#[test]
fn cues_are_well_formed_stereo_wav_files() {
    for cue in [Cue::Open, Cue::Close] {
        let bytes = wav(cue);
        let number = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());

        assert_eq!(&bytes[..4], b"RIFF");
        assert_eq!(&bytes[8..16], b"WAVEfmt ");
        assert_eq!(number(4) as usize, bytes.len() - 8);
        assert_eq!(number(24), RATE);
        assert_eq!(number(40) as usize, bytes.len() - 44);
    }
}

#[test]
fn cues_are_gentle_and_free_of_clicks() {
    for (cue, limit) in [(Cue::Open, 0.33), (Cue::Close, 0.21)] {
        let frames = samples(cue);
        assert!(peak(&frames) > limit / 2.0, "{cue:?} is nearly silent");
        assert!(peak(&frames) <= limit, "{cue:?} is too loud");
        assert!(peak(&frames[..1]) < 0.01);
        assert!(peak(&frames[frames.len() - 1..]) < 0.001);
    }
}

#[test]
fn opening_travels_from_right_to_left_like_the_wave() {
    let frames = samples(Cue::Open);
    let at = |seconds: f32| (seconds * RATE as f32) as usize;

    let start = &frames[..at(0.15)];
    assert!(energy(start, 1) > 2.0 * energy(start, 0));
    let later = &frames[at(0.45)..at(0.7)];
    assert!(energy(later, 0) > energy(later, 1));
}

#[test]
fn the_menu_asks_for_a_sound_when_it_opens_and_closes() {
    let mut menu = Menu::new(Vec::new());
    menu.set_viewport(1920.0, 1080.0);
    let button = menu.button_rect();

    menu.click(button.x + 1.0, button.y + 1.0);
    assert_eq!(menu.take_cue(), Some(Cue::Open));
    assert_eq!(menu.take_cue(), None);

    menu.close();
    assert_eq!(menu.take_cue(), Some(Cue::Close));
    menu.close();
    assert_eq!(menu.take_cue(), None);
}

#[test]
fn a_muted_menu_stays_silent_until_switched_on() {
    let mut menu = Menu::new(Vec::new()).with_sound(false);
    menu.set_viewport(1920.0, 1080.0);
    let button = menu.button_rect();

    menu.click(button.x + 1.0, button.y + 1.0);
    assert_eq!(menu.take_cue(), None);

    let switch = menu.sound_rect(menu.panel_rect());
    let action = menu.click(switch.x + 1.0, switch.y + 1.0);

    assert_eq!(action, Some(MenuAction::SetSound(true)));
    assert_eq!(menu.take_cue(), Some(Cue::Close));
}

/// Writes both cues to `DEXCORD_SOUND_DIR` for listening.
#[test]
#[ignore = "manual preview helper"]
fn dump_sounds() {
    let dir = std::path::PathBuf::from(std::env::var("DEXCORD_SOUND_DIR").unwrap());
    std::fs::write(dir.join("dexcord-open.wav"), wav(Cue::Open)).unwrap();
    std::fs::write(dir.join("dexcord-close.wav"), wav(Cue::Close)).unwrap();
}
