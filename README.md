# Funki

Flashcards and notes in one calm, pastel app. Written in pure Rust (egui/eframe), for Windows and Linux.

## Features

- **Pass or Repeat.** A repeated card returns after the next *x* distinct cards, again and again until you pass it. You choose *x* (3 to 10, default 10) in Settings → Study.
- **One face at a time.** Click the card to flip between term and meaning; both are never shown together.
- **Focus mode.** Studying hides everything except the card, a progress line, a gem jar and two buttons.
- **Gems.** Every pass earns a gem in that deck's jar (25 gems per level). Undo takes it back.
- **Anki import and export.** Reads `.apkg` from all Anki layouts (legacy, `anki21`, `anki21b`), including pictures and sounds. Exports `.apkg` (schema 11, opens in current Anki). CSV files can still be imported.
- **Create tab.** Two sections. *Create Notes*: a Markdown notes area with folders, pinning, search and a full-page editor (select text in a note to turn it into cards). *Create Flashcards*: write a card into any deck (or a new one) with `Ctrl+Enter`, or paste many lines (`term - meaning`, `term: meaning`, `term ; meaning`, tab) at once; the cards you added are listed below and can be deleted one by one or all together (undoable).
- **Tests.** A Tests tab with 20/50/100 random, non-repeating questions per deck (term and meaning, both directions), a live timer, a question navigator, an answer key, and a score history with time per question. Wrong answers are drawn from plausible cards of the same deck, the right answer's position is random with no streaks, and nothing is based on your earlier tests. Optionally each answer locks and shows the right one (green) straight away. Results show the right answer in green and a wrong pick in orange. *Your progress* keeps a brief history (a score line, average, best, trend) that can be reset, with undo.
- **Goals and quick tests.** Set a goal (10/20/30/50 cards). When the round ends, take a quick test on exactly those cards, practise them again, or move on to the next new cards. The cycle repeats for new cards.
- **Flashcards tab.** Three views (cards, list, grid), five orders (your own, name, newest, most learned, most cards), drag a deck by its grip (or use *Move up/down/top/bottom* in its menu) to arrange decks your way; sub-decks stay under their parent and can be folded away or unfolded (one deck, or all at once). *Delete all* removes every deck after a confirmation and can be undone. All of this is remembered.
- **Sound effects.** Short synthesised sounds for passing, learning a card, repeating, milestones (every 10 passes), level-ups, finishing a round or a deck, and test results. Off switch, volume and a sample button are in Settings → Sound; with effects off the sound device is never opened, and effects never cut off a word being read aloud.
- **Time keeper.** Each deck adds up the time you practise and test it, across visits, and records how long it took to complete (for example `1008 h (42 days)`).
- **Edit while practising.** Press `E` or the pencil to fix or extend a card mid-practice. Edits survive re-imports. Resetting a deck asks whether to keep or clear your edits.
- **Adaptive card size.** The practice card grows with the amount of content.
- **Tidy imports.** A back that merely repeats the front is hidden (switchable in Settings); text damaged by a wrong encoding is repaired when certain; sounds are matched even if the file name differs in encoding or case.
- **Two-way cards are merged.** Anki's *Basic (and reversed card)* stores each note twice, once as term → meaning and once swapped. Funki cards already flip, and tests ask in both directions, so the swapped twin is merged into the original on import; exact duplicates are skipped. For decks imported earlier, use *Clean up cards* (deck menu) or *Settings → Clean up all decks*; both ask first and can be undone.
- **Remembers your choices.** Theme, colour, language, zoom, window size and position, last screen and deck, goal, test options, notes view/sort/section/editor mode, the Create section and its options, and the activity-chart range are saved and restored.
- **Tidy uninstall.** The Windows uninstaller removes logs and start-up notes and asks whether to keep your decks, notes, settings and progress (default: keep), so a reinstall picks up where you left off.
- **Statistics.** Streaks, 30-day activity chart, pass rate, study time, per-deck progress, trouble spots.
- **Languages.** English, German, Spanish, Turkish, Persian (right-to-left layout, Vazirmatn font). Translations were machine-written and need native review.
- **Responsive.** Works from 340 px wide upward; narrow windows get a bottom tab bar.

## Keys

While studying: Space/Enter/Tab flip · ←/1 Repeat · →/2 Pass · Z/Backspace undo · E edit · Esc exit · F11 full screen (arrows swap in Persian).

Everywhere else (not while typing): Tab / Shift+Tab next / previous tab · Backspace back · Page Up / Page Down / Home / End scroll. In a test: 1–4 choose · Enter or Tab next · Backspace previous.

Scrolling with the mouse wheel is faster than egui's default.

## Build

```
# Linux build libraries (Ubuntu / Debian)
sudo apt-get install pkg-config libasound2-dev libxkbcommon-dev libwayland-dev libfontconfig1-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev libgl1-mesa-dev
cargo run --release
cargo test
# optional developer checks
cargo test --release --lib big_library -- --ignored --nocapture   # 50k-card timing
FUNKI_AUDIO_SAMPLES=some/folder cargo test --bin funki sample_dir -- --ignored --nocapture
python tools/verify_with_anki.py target/release/examples/anki_tool   # needs `pip install anki`
python tools/media_names.py target/release/examples/anki_tool
```

Data lives in your user data folder (see Settings → Your data). Set `FUNKI_DATA` to use another folder.

## Releases

Push a tag such as `v1.0.0`. GitHub Actions builds a `.deb` and `.tar.gz` (Linux), a Windows installer (Inno Setup) and a portable `.zip`, and attaches them to a release. Dependabot keeps Cargo crates and Actions up to date.

## Known limits

- Drag-and-drop of files does not work on Wayland (winit limitation); use Import.
- SVG images and online images in Anki cards are not shown.
- Anki scheduling data is not carried over; cards start fresh.
- Window-resize flicker on Windows 10 could not be reproduced or tested here. Funki now keeps one frame queued, and *Settings → Graphics* offers other drawing modes (including a DirectComposition one) to try; please report which works.
- Not yet tested on a real Windows machine or with a real audio device. Audio decoding is unit-tested; actual playback could not be heard during development. Supported audio: WAV, MP3, OGG/Vorbis, FLAC, AAC/M4A/MP4, AIFF, CAF, MKV/WebM and ADPCM (tested with real encoder output). Opus and MP2 are not supported.
- Colour emoji are not drawn (egui limitation). Fonts for CJK/Arabic/Indic scripts come from your system; install `fonts-noto-core` and `fonts-noto-cjk` if symbols show as boxes.
- Decks imported with an older Funki version are not repaired automatically: use the deck's `…` menu → *Clean up cards* (it repairs text that is certainly mis-decoded, merges reversed twins and removes exact duplicates, and can be undone), or import the deck again.
- Text that looks odd in a deck (for example ASCII-spelled pronunciations such as `/'æbrougeit/`, or typos) is stored that way in the deck itself and is shown as written.

## Licences

Funki: MIT. Fonts: Inter, Vazirmatn (SIL OFL), Lucide icons (ISC); see `assets/fonts`.

## Troubleshooting: the window does not open

Funki starts in two parts: a small launcher and the window process it watches. If the window process crashes,
hangs for 30 s or fails before drawing anything, the launcher automatically tries the next way of drawing
(Windows: DirectX 12, OpenGL, software DirectX, Vulkan; Linux: GPU, software, OpenGL) and remembers the one that
worked in `renderer.txt`. If none works it shows a message with what happened to each attempt.

Everything is written to `funki.log`: next to `funki.exe` in the portable version (or any folder you can write to),
otherwise in the data folder (Windows: `%APPDATA%\funki\Funki\data`, Linux: `~/.local/share/funki`), otherwise in the
temporary folder. It records the Windows version, the graphics adapters, every start-up step, warnings from the graphics
libraries, panics, and how each attempt ended together with the last step the window process reached. If Funki still does not open, send that file. To force a renderer set `FUNKI_RENDERER` to
one of `wgpu`, `wgpu-software`, `glow`, `wgpu-vulkan`; to run without the launcher set `FUNKI_NO_LAUNCHER=1`.
Updating the graphics driver usually fixes the rest.

## Keeping dependencies and workflows healthy

- Before pushing: `python tools/check_repo.py` confirms that `Cargo.lock`, `.github/dependabot.yml` and
  `.github/workflows/*.yml` are in the repository root **and tracked by git**. The hidden `.github` folder is easy to
  lose when uploading files in a browser; if Dependabot says
  `/action.yml or /.github/workflows/<anything>.yml not found`, the workflow files are missing from the default branch.
- CI's `config` job validates the workflows (actionlint, GitHub's schema) and `dependabot.yml` on every pull request.
- Merge Dependabot pull requests only when CI is green. The `egui`/`eframe` family is grouped so it moves together.
- Run the same workflow checks locally before pushing (shellcheck is what flagged unquoted variables in a workflow script):
  `pip install check-jsonschema actionlint-py shellcheck-py`, then `actionlint .github/workflows/*.yml`.
- After fixing a workflow on `main`, open Dependabot pull requests keep their old copy of it. Comment
  `@dependabot rebase` on each one so CI runs with the fixed workflow.
- `windows-sys` and `actions/checkout` major bumps are left to their own pull requests: the Windows CI job is what
  compiles the Windows-only code.
