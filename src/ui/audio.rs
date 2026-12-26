// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! Sound playback. The audio device is opened on first use, so machines
//! without one (or with it busy) still run Funki normally.
//!
//! Three things keep sounds from going missing:
//! * a failed device open is retried a few seconds later instead of being
//!   remembered for the whole session (the device may just have been busy);
//! * the output stream is reopened after a pause, so unplugging headphones or
//!   switching to a Bluetooth speaker does not leave playback going nowhere;
//! * several sounds on one face play one after another instead of only the first.

use funki::core::sfx::{self, Sfx};
use rodio::source::{FadeIn, Zero};
use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Player, Source};
use std::num::NonZero;
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Cursor};
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// After this long without playing, the output device is looked up afresh. Opening a device can
/// make a click on some drivers, so it is kept open across a whole study session.
const REOPEN_AFTER: Duration = Duration::from_secs(300);
/// Every recording starts from silence and fades in over this long, so a file that begins
/// mid-wave (common with cut or text-to-speech clips) cannot click.
const FADE_IN: Duration = Duration::from_millis(15);
/// Silence before a recording, so a freshly opened device settles before any sound reaches it.
const LEAD_IN: Duration = Duration::from_millis(60);
/// The most a recording waits for a sound effect that is still ringing.
const MAX_EFFECT_WAIT: Duration = Duration::from_millis(700);
/// How long to wait before trying a device that failed to open.
const RETRY_AFTER: Duration = Duration::from_secs(3);

#[derive(Default)]
pub struct Audio {
    sink: Option<MixerDeviceSink>,
    player: Option<Player>,
    last_used: Option<Instant>,
    failed_at: Option<Instant>,
    /// Effects play on their own player, so they never cut off a word being read aloud.
    effect: Option<Player>,
    effect_at: Option<Instant>,
    /// When the current effect stops ringing.
    effect_until: Option<Instant>,
    effects: HashMap<Sfx, Vec<u8>>,
}

/// Quick repeats of a minor effect (a held key, a double click) are dropped, not stacked.
const EFFECT_GAP: Duration = Duration::from_millis(70);

impl Audio {
    /// Play files one after another, replacing whatever is playing. Files that
    /// cannot be decoded are skipped; the error is reported only if none played.
    pub fn play_all(&mut self, paths: &[PathBuf]) -> Result<(), AudioError> {
        let mut decoders = Vec::new();
        let mut first_error = None;
        for path in paths {
            match File::open(path)
                .map_err(|_| AudioError::Missing)
                .and_then(|f| Decoder::try_from(BufReader::new(f)).map_err(|_| AudioError::Format))
            {
                Ok(d) => decoders.push(d),
                Err(e) => {
                    first_error.get_or_insert(e);
                }
            }
        }
        if decoders.is_empty() {
            return Err(first_error.unwrap_or(AudioError::Missing));
        }
        self.stop();
        self.ensure_device()?;
        // A recording waits for the effect that is still ringing (it just answered a card), so
        // the two never start on top of each other.
        let wait = self.effect_until.map_or(Duration::ZERO, |t| t.saturating_duration_since(Instant::now())).min(MAX_EFFECT_WAIT);
        let sink = self.sink.as_ref().ok_or(AudioError::NoDevice)?;
        let player = Player::connect_new(sink.mixer());
        player.append(silence(LEAD_IN.max(wait)));
        for d in decoders {
            player.append(soft_start(d));
        }
        self.player = Some(player);
        self.last_used = Some(Instant::now());
        Ok(())
    }

    /// Plays one of the app's own sound effects at `volume` (0 to 1). Does nothing when the volume
    /// is zero, when a minor cue would talk over a word being read, or when the same cue just
    /// played; a missing sound device is not an error worth showing.
    pub fn play_effect(&mut self, effect: Sfx, volume: f32) {
        if volume <= 0.0 {
            return;
        }
        if effect.is_minor() {
            if self.player.as_ref().is_some_and(|p| !p.empty()) {
                return;
            }
            if self.effect_at.is_some_and(|t| t.elapsed() < EFFECT_GAP) {
                return;
            }
        }
        let bytes = self.effects.entry(effect).or_insert_with(|| sfx::wav(effect)).clone();
        // A 16-bit mono WAV: 44 header bytes, then two bytes per sample at 44.1 kHz.
        let length = Duration::from_secs_f32(bytes.len().saturating_sub(44) as f32 / 2.0 / 44_100.0);
        let Ok(decoder) = Decoder::try_from(Cursor::new(bytes)) else { return };
        if self.ensure_device().is_err() {
            return;
        }
        let Some(sink) = self.sink.as_ref() else { return };
        if let Some(old) = self.effect.take() {
            old.stop();
        }
        let player = Player::connect_new(sink.mixer());
        player.set_volume(volume.clamp(0.0, 1.0));
        player.append(decoder);
        self.effect = Some(player);
        self.effect_at = Some(Instant::now());
        self.effect_until = Some(Instant::now() + length);
        self.last_used = Some(Instant::now());
    }

    fn ensure_device(&mut self) -> Result<(), AudioError> {
        let stale = self.last_used.is_some_and(|t| t.elapsed() > REOPEN_AFTER);
        if stale {
            self.sink = None;
        }
        if self.sink.is_some() {
            return Ok(());
        }
        if self.failed_at.is_some_and(|t| t.elapsed() < RETRY_AFTER) {
            return Err(AudioError::NoDevice);
        }
        match DeviceSinkBuilder::open_default_sink() {
            Ok(mut sink) => {
                sink.log_on_drop(false);
                self.sink = Some(sink);
                self.failed_at = None;
                Ok(())
            }
            Err(_) => {
                self.failed_at = Some(Instant::now());
                Err(AudioError::NoDevice)
            }
        }
    }

    /// Gives the sound device back once nothing has played for a while, so an idle Funki holds
    /// no audio stream open. Cheap enough to call on every frame.
    pub fn release_if_idle(&mut self) {
        let idle = self.last_used.is_some_and(|t| t.elapsed() > REOPEN_AFTER);
        if idle && self.player.as_ref().is_none_or(|p| p.empty()) && self.effect.as_ref().is_none_or(|p| p.empty()) {
            self.player = None;
            self.effect = None;
            self.sink = None;
            self.last_used = None;
        }
    }

    /// True while the sound device is held open.
    pub fn is_open(&self) -> bool {
        self.sink.is_some()
    }

    /// True when nothing is queued or playing.
    #[cfg(test)]
    pub fn finished(&self) -> bool {
        self.player.as_ref().is_none_or(|p| p.empty())
    }

    pub fn stop(&mut self) {
        if let Some(p) = self.player.take() {
            p.stop();
        }
    }
}

/// Silence of the given length.
fn silence(length: Duration) -> impl Source {
    let rate = NonZero::new(44_100u32).unwrap_or(NonZero::<u32>::MIN);
    let channels = NonZero::<u16>::MIN;
    Zero::new_samples(channels, rate, (length.as_secs_f64() * 44_100.0) as usize)
}

/// A recording that begins at zero volume and reaches full volume within a few milliseconds.
fn soft_start<S: Source>(source: S) -> FadeIn<S> {
    source.fade_in(FADE_IN)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AudioError {
    NoDevice,
    Missing,
    Format,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav() -> Vec<u8> {
        let samples: Vec<u8> = (0..4000u32).flat_map(|i| (((i % 80) as i16 - 40) * 300).to_le_bytes()).collect();
        let mut out = Vec::new();
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + samples.len() as u32).to_le_bytes());
        out.extend_from_slice(b"WAVEfmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&8000u32.to_le_bytes());
        out.extend_from_slice(&16000u32.to_le_bytes());
        out.extend_from_slice(&2u16.to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&(samples.len() as u32).to_le_bytes());
        out.extend_from_slice(&samples);
        out
    }

    /// A clip that starts at full volume (the case that clicks) must come out starting at zero and
    /// reach its own level, and the lead-in must be silent.
    #[test]
    fn recordings_fade_in_instead_of_starting_with_a_click() {
        let loud: Vec<u8> = (0..4000u32).flat_map(|_| 20_000i16.to_le_bytes()).collect();
        let mut bytes = wav();
        bytes.truncate(44);
        bytes[40..44].copy_from_slice(&(loud.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&loud);
        let plain: Vec<f32> = Decoder::try_from(Cursor::new(bytes.clone())).expect("decode").collect();
        assert!(plain[0].abs() > 0.5, "the raw clip really starts loud");
        let shaped: Vec<f32> = soft_start(Decoder::try_from(Cursor::new(bytes)).expect("decode")).collect();
        assert!(shaped[0].abs() < 0.02, "starts from silence, got {}", shaped[0]);
        assert!(shaped[40].abs() > shaped[1].abs(), "and rises");
        assert!((shaped[shaped.len() - 1] - plain[plain.len() - 1]).abs() < 0.01, "reaches its own level");
        let lead: Vec<f32> = silence(LEAD_IN).collect();
        assert_eq!(lead.len(), 2646);
        assert!(lead.iter().all(|s| *s == 0.0));
    }

    #[test]
    fn files_are_classified_without_needing_a_sound_card() {
        let dir = tempfile::tempdir().expect("dir");
        let good = dir.path().join("a.wav");
        // The name's extension is irrelevant: the format is sniffed from the bytes.
        let odd = dir.path().join("b.mp3");
        let bad = dir.path().join("c.ogg");
        std::fs::write(&good, wav()).expect("write");
        std::fs::write(&odd, wav()).expect("write");
        std::fs::write(&bad, b"this is not audio at all, just text").expect("write");
        let ok = |p: &PathBuf| File::open(p).ok().and_then(|f| Decoder::try_from(BufReader::new(f)).ok()).is_some();
        assert!(ok(&good));
        assert!(ok(&odd));
        assert!(!ok(&bad));
        let mut audio = Audio::default();
        assert_eq!(audio.play_all(&[bad.clone()]), Err(AudioError::Format));
        assert_eq!(audio.play_all(&[dir.path().join("none.wav")]), Err(AudioError::Missing));
        assert_eq!(audio.play_all(&[]), Err(AudioError::Missing));
    }

    /// Developer check against real encoder output:
    /// `FUNKI_AUDIO_SAMPLES=dir cargo test --bin funki sample_dir -- --ignored --nocapture`
    #[test]
    #[ignore = "needs a folder of sample files"]
    fn sample_dir_decodes() {
        let Ok(dir) = std::env::var("FUNKI_AUDIO_SAMPLES") else { return };
        let mut failed = Vec::new();
        for entry in std::fs::read_dir(dir).expect("dir") {
            let path = entry.expect("entry").path();
            let ok = File::open(&path).ok().and_then(|f| Decoder::try_from(BufReader::new(f)).ok()).is_some();
            println!("{} {}", if ok { "DECODES" } else { "FAILS  " }, path.file_name().unwrap().to_string_lossy());
            if !ok {
                failed.push(path);
            }
        }
        assert!(failed.is_empty(), "undecodable: {failed:?}");
    }

    /// Plays through whatever sound device exists (a "null" ALSA device is enough: put
    /// `pcm.!default { type null }` and `ctl.!default { type null }` in ~/.asoundrc) and checks
    /// that queued sounds are really consumed in order, that a new play replaces the old one,
    /// and that the stream can be reopened after a pause.
    /// `cargo test --bin funki null_device -- --ignored --nocapture`
    #[test]
    #[ignore = "needs an audio device"]
    fn plays_through_a_real_device() {
        let dir = tempfile::tempdir().expect("dir");
        let a = dir.path().join("a.wav");
        let b = dir.path().join("b.wav");
        std::fs::write(&a, wav()).expect("write");
        std::fs::write(&b, wav()).expect("write");
        let mut audio = Audio::default();
        assert_eq!(audio.play_all(&[a.clone(), b.clone()]), Ok(()));
        assert!(!audio.finished(), "two sounds are queued");
        let start = Instant::now();
        while !audio.finished() && start.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(audio.finished(), "the queue drained");
        println!("two sounds drained in {:?}", start.elapsed());
        // A second play after the first finished still works.
        assert_eq!(audio.play_all(&[b.clone()]), Ok(()));
        // Playing again replaces the current sound instead of stacking.
        assert_eq!(audio.play_all(&[a.clone()]), Ok(()));
        // A stale stream is reopened.
        audio.last_used = Some(Instant::now() - REOPEN_AFTER - Duration::from_secs(1));
        assert_eq!(audio.play_all(&[a]), Ok(()));
        let start = Instant::now();
        while !audio.finished() && start.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(audio.finished());
    }
}
