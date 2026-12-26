// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! Developer probe: decodes a file the way Funki does and prints the loudest sample in each
//! 5 ms slice of the first 200 ms, to spot clicks or chirps at the start of a recording.
use rodio::{Decoder, Source};
use std::{fs::File, io::BufReader};

fn main() {
    for path in std::env::args().skip(1) {
        let decoder = Decoder::try_from(BufReader::new(File::open(&path).expect("open"))).expect("decode");
        let (rate, channels) = (decoder.sample_rate().get(), decoder.channels().get());
        let per_slice = (rate as usize / 200) * channels as usize;
        let samples: Vec<f32> = decoder.take(per_slice * 40).collect();
        let peaks: Vec<String> = samples.chunks(per_slice).map(|c| format!("{:.3}", c.iter().fold(0f32, |m, s| m.max(s.abs())))).collect();
        println!("{path}: {rate} Hz x{channels}; first sample {:.4}; 5 ms peaks: {}", samples.first().copied().unwrap_or(0.0), peaks.join(" "));
    }
}
