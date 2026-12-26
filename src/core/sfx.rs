// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! The small sound effects, made from scratch: soft sine tones with a quick attack and a smooth
//! fade, so there are no sound files to ship, no clicks, and nothing loud. Each effect is a short
//! WAV (mono, 16 bit) that the audio player decodes like any other sound.

use std::f32::consts::TAU;

const RATE: u32 = 44_100;
/// Nothing is ever louder than this, so stacked notes can't clip.
const PEAK: f32 = 0.72;

/// Every effect the app can make.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Sfx {
    /// A card was passed.
    Pass,
    /// A card that had needed repeating was finally passed.
    Learned,
    /// A card was sent back to be repeated.
    Repeat,
    /// Every tenth pass of a session.
    Milestone,
    /// A gem jar filled up to the next level.
    LevelUp,
    /// A session (the goal) is finished.
    RoundDone,
    /// Every card of the deck has been passed.
    DeckDone,
    /// A test answer was right (instant feedback).
    Correct,
    /// A test answer was wrong (instant feedback).
    Wrong,
    /// A test finished with an unremarkable score.
    TestDone,
    /// A test finished with a good score.
    TestGood,
    /// A test finished with every answer right.
    TestPerfect,
}

impl Sfx {
    pub const ALL: [Sfx; 12] = [
        Sfx::Pass,
        Sfx::Learned,
        Sfx::Repeat,
        Sfx::Milestone,
        Sfx::LevelUp,
        Sfx::RoundDone,
        Sfx::DeckDone,
        Sfx::Correct,
        Sfx::Wrong,
        Sfx::TestDone,
        Sfx::TestGood,
        Sfx::TestPerfect,
    ];

    /// Short effects that must not talk over a word being read aloud.
    pub fn is_minor(self) -> bool {
        matches!(self, Sfx::Pass | Sfx::Repeat | Sfx::Correct | Sfx::Wrong)
    }

    /// The effect for the best thing that happened with one answer to a study card.
    pub fn for_answer(passed: bool, was_repeating: bool, session_passes: usize, level_up: bool, round_done: bool, deck_done: bool) -> Sfx {
        if !passed {
            Sfx::Repeat
        } else if deck_done {
            Sfx::DeckDone
        } else if round_done {
            Sfx::RoundDone
        } else if level_up {
            Sfx::LevelUp
        } else if session_passes > 0 && session_passes.is_multiple_of(10) {
            Sfx::Milestone
        } else if was_repeating {
            Sfx::Learned
        } else {
            Sfx::Pass
        }
    }

    /// The effect for a finished test; `score` runs from 0 to 1.
    pub fn for_test(score: f32) -> Sfx {
        if score >= 0.999 {
            Sfx::TestPerfect
        } else if score >= 0.8 {
            Sfx::TestGood
        } else {
            Sfx::TestDone
        }
    }
}

// Note frequencies (Hz), a major pentatonic scale so every combination sounds pleasant.
const C4: f32 = 261.63;
const D4: f32 = 293.66;
const E4: f32 = 329.63;
const A4: f32 = 440.0;
const C5: f32 = 523.25;
const D5: f32 = 587.33;
const E5: f32 = 659.25;
const G5: f32 = 783.99;
const A5: f32 = 880.0;
const C6: f32 = 1046.5;
const E6: f32 = 1318.5;

/// One soft note: a sine with a trace of its octave, a 6 ms attack and an exponential fade.
struct Note {
    freq: f32,
    start: f32,
    length: f32,
    gain: f32,
}

fn n(freq: f32, start: f32, length: f32, gain: f32) -> Note {
    Note { freq, start, length, gain }
}

fn notes(sfx: Sfx) -> Vec<Note> {
    match sfx {
        Sfx::Pass => vec![n(C6, 0.0, 0.16, 0.5)],
        Sfx::Learned => vec![n(G5, 0.0, 0.14, 0.5), n(C6, 0.08, 0.22, 0.55)],
        Sfx::Repeat => vec![n(A4, 0.0, 0.12, 0.42), n(E4, 0.07, 0.2, 0.38)],
        Sfx::Milestone => vec![n(C5, 0.0, 0.16, 0.5), n(E5, 0.09, 0.16, 0.5), n(G5, 0.18, 0.16, 0.5), n(C6, 0.27, 0.36, 0.55)],
        Sfx::LevelUp => vec![n(G5, 0.0, 0.14, 0.45), n(C6, 0.08, 0.14, 0.45), n(E6, 0.16, 0.14, 0.45), n(C6, 0.3, 0.1, 0.3), n(E6, 0.34, 0.4, 0.5)],
        Sfx::RoundDone => vec![n(C5, 0.0, 0.2, 0.5), n(G5, 0.14, 0.2, 0.5), n(E5, 0.28, 0.2, 0.45), n(C6, 0.42, 0.5, 0.55)],
        Sfx::DeckDone => vec![
            n(C5, 0.0, 0.18, 0.5),
            n(E5, 0.12, 0.18, 0.5),
            n(G5, 0.24, 0.18, 0.5),
            n(C6, 0.36, 0.2, 0.5),
            n(G5, 0.5, 0.12, 0.35),
            n(C6, 0.58, 0.14, 0.4),
            n(E6, 0.7, 0.8, 0.55),
            n(C5, 0.7, 0.8, 0.3),
        ],
        Sfx::Correct => vec![n(E5, 0.0, 0.1, 0.42), n(A5, 0.06, 0.18, 0.45)],
        Sfx::Wrong => vec![n(D4, 0.0, 0.16, 0.4), n(C4, 0.09, 0.24, 0.36)],
        Sfx::TestDone => vec![n(E5, 0.0, 0.18, 0.45), n(D5, 0.14, 0.18, 0.4), n(C5, 0.28, 0.4, 0.4)],
        Sfx::TestGood => vec![n(C5, 0.0, 0.16, 0.5), n(E5, 0.1, 0.16, 0.5), n(G5, 0.2, 0.16, 0.5), n(C6, 0.3, 0.5, 0.55)],
        Sfx::TestPerfect => vec![
            n(C5, 0.0, 0.14, 0.5),
            n(E5, 0.08, 0.14, 0.5),
            n(G5, 0.16, 0.14, 0.5),
            n(C6, 0.24, 0.14, 0.5),
            n(E6, 0.34, 0.22, 0.5),
            n(C6, 0.5, 0.12, 0.35),
            n(E6, 0.58, 0.9, 0.55),
            n(G5, 0.58, 0.9, 0.3),
        ],
    }
}

/// The effect as mono samples between -1 and 1.
pub fn samples(sfx: Sfx) -> Vec<f32> {
    let list = notes(sfx);
    let total = list.iter().map(|x| x.start + x.length).fold(0.0, f32::max) + 0.25;
    let count = (total * RATE as f32) as usize;
    let mut out = vec![0.0f32; count];
    for note in &list {
        let first = (note.start * RATE as f32) as usize;
        // The tail runs well past the nominal length so the decay is smooth, never cut off.
        let span = ((note.length + 0.2) * RATE as f32) as usize;
        for i in 0..span {
            let Some(slot) = out.get_mut(first + i) else { break };
            let t = i as f32 / RATE as f32;
            let attack = (t / 0.006).min(1.0);
            let decay = (-t * (3.2 / note.length.max(0.05))).exp();
            let wave = (TAU * note.freq * t).sin() + 0.18 * (TAU * 2.0 * note.freq * t).sin();
            *slot += wave * attack * decay * note.gain * 0.6;
        }
    }
    // A final fade guarantees the file ends in silence, which is what prevents an audible click.
    let fade = (0.03 * RATE as f32) as usize;
    let len = out.len();
    for i in 0..fade.min(len) {
        out[len - 1 - i] *= i as f32 / fade as f32;
    }
    let peak = out.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    if peak > PEAK {
        out.iter_mut().for_each(|v| *v *= PEAK / peak);
    }
    out
}

/// The effect as a complete WAV file.
pub fn wav(sfx: Sfx) -> Vec<u8> {
    let pcm: Vec<u8> = samples(sfx).iter().flat_map(|s| ((s.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16).to_le_bytes()).collect();
    let mut out = Vec::with_capacity(44 + pcm.len());
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + pcm.len() as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&RATE.to_le_bytes());
    out.extend_from_slice(&(RATE * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
    out.extend_from_slice(&pcm);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_effect_is_audible_short_and_never_clips() {
        for sfx in Sfx::ALL {
            let s = samples(sfx);
            let seconds = s.len() as f32 / RATE as f32;
            let peak = s.iter().fold(0.0f32, |m, v| m.max(v.abs()));
            assert!(peak > 0.15, "{sfx:?} is too quiet ({peak})");
            assert!(peak <= PEAK + 0.001, "{sfx:?} is too loud ({peak})");
            assert!(seconds > 0.1 && seconds < 2.0, "{sfx:?} lasts {seconds}s");
            assert!(s.last().copied().unwrap_or(1.0).abs() < 0.001, "{sfx:?} must end in silence so it doesn't click");
            assert!(s.iter().all(|v| v.is_finite()));
        }
    }

    #[test]
    fn wav_files_have_a_valid_header_and_the_right_size() {
        for sfx in Sfx::ALL {
            let w = wav(sfx);
            assert_eq!(&w[0..4], b"RIFF");
            assert_eq!(&w[8..16], b"WAVEfmt ");
            let data_len = u32::from_le_bytes([w[40], w[41], w[42], w[43]]) as usize;
            assert_eq!(w.len(), 44 + data_len);
            assert_eq!(data_len, samples(sfx).len() * 2);
        }
    }

    #[test]
    fn the_most_important_thing_wins_for_a_study_answer() {
        // passed, was_repeating, session_passes, level_up, round_done, deck_done
        assert_eq!(Sfx::for_answer(false, false, 4, true, true, true), Sfx::Repeat, "a repeat is always just a repeat");
        assert_eq!(Sfx::for_answer(true, true, 10, true, true, true), Sfx::DeckDone);
        assert_eq!(Sfx::for_answer(true, false, 10, true, true, false), Sfx::RoundDone);
        assert_eq!(Sfx::for_answer(true, false, 10, true, false, false), Sfx::LevelUp);
        assert_eq!(Sfx::for_answer(true, true, 20, false, false, false), Sfx::Milestone);
        assert_eq!(Sfx::for_answer(true, true, 7, false, false, false), Sfx::Learned);
        assert_eq!(Sfx::for_answer(true, false, 7, false, false, false), Sfx::Pass);
        assert_eq!(Sfx::for_answer(true, false, 0, false, false, false), Sfx::Pass);
    }

    #[test]
    fn test_sounds_follow_the_score() {
        assert_eq!(Sfx::for_test(1.0), Sfx::TestPerfect);
        assert_eq!(Sfx::for_test(0.85), Sfx::TestGood);
        assert_eq!(Sfx::for_test(0.4), Sfx::TestDone);
        assert_eq!(Sfx::for_test(0.0), Sfx::TestDone);
    }

    #[test]
    fn only_short_cues_count_as_minor() {
        assert!(Sfx::Pass.is_minor() && Sfx::Repeat.is_minor());
        assert!(!Sfx::DeckDone.is_minor() && !Sfx::Milestone.is_minor() && !Sfx::TestPerfect.is_minor());
    }
}
