# Funki

A fast, Rust-native flashcard app for **Windows** and **Linux (Ubuntu 24.04 / 26.04 LTS)**, with Anki deck
support and a separate notes area.

- **Calm study mode:** a distraction-free full page (no sidebar, optional fullscreen). Click the card to flip it - as often as you like; you
  only ever see the term *or* the meaning - then **Pass** or **Repeat**. A repeated card comes back after the next
  10 cards (configurable) until you pass it.
- **Rewards:** every Pass drops a gem into the deck's bucket; five passes in a row earn a sparkle; a full bucket is a level.
- **Tests:** pick any deck and 20, 50 or 100 random questions. Each question shows the front *or* the back of a card
  (random) and asks for the other side, with an answer key at the end. Works with pictures and sound.
- **Statistics:** streak, cards per day, card maturity, per-deck progress bars, plus test analysis: score trend, your
  hardest tests, your 10 most difficult flashcards (front and back counted as one card), accuracy by direction and
  smart insights.
- **Colour-coded cards:** the front of every card is blue and the back is apricot, in every deck.
- **Reset a deck** on demand (optionally with its gems and test history).
- **Anki decks with images and sounds:** import `.apkg` / `.colpkg` (old and new formats), export `.apkg`; also CSV and
  Anki-style text files. Images are shown on the cards and `[sound:...]` clips are played.
- **Notes area**, separate from flashcards, with *card from selection* and *extract cards from `term :: meaning` lines*.
- **Soft colour schemes** (Lavender, Mint, Sky, Peach, Rose, Sand) in light and dark.
- **Languages:** English, German, Spanish, Turkish and Persian. Persian is joined and ordered correctly (it is shaped
  and reordered by the app itself); search ignores case, accents, Turkish dotted/dotless i and Persian/Arabic variants.
- **Responsive:** the window can be resized freely; the sidebar collapses to icons and two-pane screens switch to one pane.
- **Remembers where you left off:** window size and position, last screen, last deck/card/note, settings.
- Decks, notes and statistics are plain JSON files, easy to back up.

## Install

Download from the [Releases](../../releases) page:

| Platform | File | Notes |
|---|---|---|
| Windows 10/11 (64-bit) | `Funki-<version>-windows-x64-setup.exe` | Per-user install, Start-menu entry, optional desktop icon and "Open with" for `.apkg`. |
| Windows | `Funki-<version>-windows-x64-portable.zip` | Unzip and run `funki.exe`. |
| Ubuntu 24.04 / 26.04 | `funki_<version>-1_amd64.deb` | `sudo apt install ./funki_*.deb` — installs the launcher, icons and `.apkg` association. |
| Other Linux (x86-64) | `Funki-<version>-x86_64.AppImage` | `chmod +x` and run. Best effort. |
| Other Linux | `funki-<version>-linux-x86_64.tar.gz` | Binary + desktop file + icons. |

Verify downloads with `SHA256SUMS.txt`.

### Where is my data?

| OS | Folder |
|---|---|
| Windows | `%APPDATA%\funki\Funki\data` |
| Linux | `~/.local/share/Funki` |

Override with the `FUNKI_DATA_DIR` environment variable (portable installs). Deleted decks and notes go to the
`trash` sub-folder instead of being erased. Settings → *Your data* shows the exact path.

## Build from source

Requires Rust **1.89 or newer** (`rustup` stable is fine).

```bash
# Ubuntu / Debian build dependencies
sudo apt install build-essential pkg-config libxkbcommon-dev libwayland-dev libx11-dev \
     libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libgl-dev libegl-dev libasound2-dev

cargo test
cargo run --release
```

On Windows install the Visual Studio C++ Build Tools and run the same two `cargo` commands.
SQLite is compiled from bundled C source (needed to read and write Anki files); everything else is Rust.

Regenerate the icons (needs Python + Pillow): `python3 tools/gen_icons.py`.

## Releasing

1. Update `version` in `Cargo.toml` and commit **`Cargo.lock`** too.
2. `git tag v0.1.0 && git push origin v0.1.0`
3. The *Release* workflow builds the Windows installer + zip, the Ubuntu `.deb` (built on Ubuntu 24.04 so it also
   runs on 26.04, then installed and checked on a real 26.04 runner), an AppImage, publishes everything on a GitHub
   Release with checksums. The tag must equal the Cargo version or the workflow stops.

You can also run the workflow manually (*Actions → Release → Run workflow*) to get the files as artifacts without
publishing.

## Keyboard shortcuts

| Keys | Action |
|---|---|
| Space / Enter | Study: flip the card |
| P / R | Study: pass / repeat |
| Z | Study: undo the last answer |
| F | Study: fullscreen |
| Esc | Study: leave the session |
| Ctrl+N | New deck, new card (inside a deck) or new note (in Notes) |
| Ctrl+O | Import decks |

## Dependency note

`eframe`/`egui` are pinned to **0.32**, `rfd` to **0.15**, `rodio` to **0.20** and `ruzstd` to **0.8**. Newer
versions (egui 0.34+, rfd 0.18, rodio 0.21) change the API this code uses, so do not bump them without porting the code.
Commit `Cargo.lock` to keep builds reproducible.

## Troubleshooting

- **Window doesn't open in a virtual machine:** the UI needs OpenGL. Try `LIBGL_ALWAYS_SOFTWARE=1 funki`.
- **Chinese / Japanese / Korean / Persian text shows as boxes (Linux):** `sudo apt install fonts-noto-cjk fonts-noto-core fonts-dejavu-core`.
- **No sound:** Funki needs an audio output device (ALSA/PulseAudio/PipeWire on Linux). Settings → Studying tells you if none was found.
- **No file dialog on Linux:** it uses the desktop portal (`xdg-desktop-portal`, present on stock Ubuntu). You can always
  drag files into the window instead.
- **Generic icon when started with `cargo run` on Wayland:** Wayland takes icons only from an installed `.desktop`
  file; install the `.deb` (or the AppImage) to see the real icon.
- **"Funki appears to be open in another window":** two windows share one data folder; close one.
- Persian/Arabic/Hebrew text is typed as plain letters (the UI toolkit cannot shape text while editing); the card preview and
  the notes *Reading view* show it joined and in the right direction, and everywhere else it is shown correctly.

## Where each icon comes from

| Place | Source |
|---|---|
| Window / taskbar button (Windows, X11) | `assets/icons/funki-256.png`, set at start-up in `src/main.rs` |
| `funki.exe` in Explorer, Start menu, pinned shortcuts | `assets/icons/funki.ico` embedded by `build.rs` |
| Installer, uninstaller, shortcuts | `funki.ico` via `packaging/windows/funki.iss` |
| Taskbar grouping on Windows | AppUserModelID `Funki.Flashcards` (code and installer shortcuts) |
| Ubuntu dock, app grid, Wayland | `funki.desktop` + `hicolor` PNGs installed by the `.deb` |

## License

MIT — see `LICENSE-MIT`. (Replace the copyright holder with your own name.)
