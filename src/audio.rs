//! Sound playback for Anki `[sound:...]` clips. The audio device lives on its own thread (audio
//! output handles are not `Send` on every platform); the UI just sends "play this file" commands.
//! Decoding uses Symphonia (pure Rust): MP3, AAC/M4A, Ogg Vorbis, FLAC, WAV.

use std::fs::File;
use std::io::BufReader;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::Arc;

enum Cmd {
    Play(PathBuf),
    Stop,
}

pub struct Audio {
    tx: Option<Sender<Cmd>>,
    /// Becomes `false` if no output device could be opened.
    pub available: Arc<AtomicBool>,
}

impl Default for Audio {
    fn default() -> Self {
        Audio { tx: None, available: Arc::new(AtomicBool::new(true)) }
    }
}

impl Audio {
    fn ensure_thread(&mut self) -> Option<&Sender<Cmd>> {
        if self.tx.is_none() {
            let (tx, rx) = channel::<Cmd>();
            let available = self.available.clone();
            let spawned = std::thread::Builder::new().name("funki-audio".into()).spawn(move || {
                let Ok((_stream, handle)) = rodio::OutputStream::try_default() else {
                    available.store(false, Ordering::Relaxed);
                    return; // dropping `rx` makes later sends fail quietly
                };
                let mut sink: Option<rodio::Sink> = None;
                for cmd in rx {
                    if let Some(old) = sink.take() {
                        old.stop();
                    }
                    if let Cmd::Play(path) = cmd {
                        let Ok(file) = File::open(&path) else { continue };
                        let Ok(source) = rodio::Decoder::new(BufReader::new(file)) else { continue };
                        let Ok(new_sink) = rodio::Sink::try_new(&handle) else { continue };
                        new_sink.append(source);
                        sink = Some(new_sink);
                    }
                }
            });
            if spawned.is_ok() {
                self.tx = Some(tx);
            } else {
                self.available.store(false, Ordering::Relaxed);
            }
        }
        self.tx.as_ref()
    }

    pub fn play(&mut self, path: PathBuf) {
        if let Some(tx) = self.ensure_thread() {
            let _ = tx.send(Cmd::Play(path));
        }
    }

    pub fn stop(&mut self) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(Cmd::Stop);
        }
    }

    pub fn is_available(&self) -> bool {
        self.available.load(Ordering::Relaxed)
    }
}
