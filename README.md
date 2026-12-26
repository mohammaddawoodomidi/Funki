# Funki

Flashcards and notes for Windows and Linux. Study with **Pass** or **Repeat**, open and share Anki decks, take tests, and grow your **Progress Tree**. Funki works offline; your data never leaves your computer.

![Flashcards](docs/screenshots/flashcards.png)
![Study](docs/screenshots/study.png)
![Statistics](docs/screenshots/statistics.png)
![Progress Tree](docs/screenshots/progress-tree.png)

## Download

Pick a file on the **Releases** page:

| System | File |
| --- | --- |
| Windows 10 / 11 | `Funki-…-windows-setup.exe` (installer) or `…-windows-portable.zip` (unzip and run) |
| Ubuntu / Debian | `funki_…_amd64.deb` (`sudo apt install ./funki_…_amd64.deb`) |
| Other Linux | `funki-…-linux-x86_64.tar.gz` (unpack and run `funki`) |

## Features

- **Study:** click a card or press Space to flip it; Pass or Repeat. Repeated cards return after 3–10 other cards.
- **Anki:** import and export `.apkg` with pictures and sounds, including SVG pictures (with text) and Image Occlusion cards (rotated masks too). CSV import too. Review schedules start fresh. Funki never runs JavaScript, but hidden hints and answers behind a simple show/hide button become a *Show* button.
- **Create:** Markdown notes, turn text into cards, or paste many cards at once.
- **Tests:** multiple choice, 20/50/100 questions, with timer, answer key and history.
- **Goals, gems, milestone labels** (500 to 5,000 cards), **statistics**, and a **Progress Tree** that follows your computer's clock: the sun and moon travel the sky, dusk glows, and new cards play back as growth when you open it.
- **Decks:** three views, each top-level deck in its own soft colour (sub-decks share it), drag to reorder, fold sub-decks.
- **Message of the day** on the Flashcards tab: one per day, from built-in sentences and any you write yourself (hide it in Settings).
- **Look:** light/dark (title bar included), five colours, card text size (−20% / normal / +20%), English, German, Spanish, Turkish; Persian, Arabic and Hebrew decks display right to left.

## Keys

Study: `Space` flip · `←`/`1` Repeat · `→`/`2` Pass · `Z` undo · `E` edit · `Esc` leave · `F11` full screen. Tests: `1`–`4` choose · `Enter` next.

## Your data

Stored in your user folder (Windows `%APPDATA%\funki\Funki\data`, Linux `~/.local/share/funki`), written crash-safely, with daily copies for 7 days. *Settings → Backup and restore* has backup, restore, a daily backup folder, cleanup and erase. A reinstall that finds old data asks whether to keep it.

## Uninstall

- **Windows:** the uninstaller asks whether to delete your data too. Your own backup files are never deleted.
- **Linux:** a package cannot touch your home folder. Use *Erase all data* first, or delete `~/.local/share/funki`.

## Good to know

- Files can't be dropped onto the window on Wayland; use Import.
- Online pictures are not loaded, and Opus audio is not supported. Other scripts in cards (type-in answers, shuffling, content built by script, hiding by a style sheet class) do nothing.
- Colour emoji are not drawn. On Linux, install `fonts-noto-core` and `fonts-noto-cjk` if some scripts show as boxes.
- Funki is open source and its data is plain files, so labels and the tree are for your own motivation only. Rewards need real answers (at least 3 a day); see `docs/INTEGRITY.md` for what is and is not checked.

## If the window does not open

Funki tries several drawing modes and remembers the one that works. `funki.log` (next to `funki.exe` in the portable version, otherwise in the data folder) says what went wrong; please attach it to an issue. *Settings → Graphics* picks another mode.

## Feedback

Open an issue on this repository's **Issues** page.

## Licence

MIT, copyright © 2026 MDO (see `LICENSE`, `NOTICE`, `AUTHORS`; cite with `CITATION.cff`; contribute with `CONTRIBUTING.md`). Releases include a `SHA256SUMS` file. Includes the Inter and Vazirmatn fonts (SIL OFL) and Lucide icons (ISC); see `THIRD-PARTY-LICENSES.txt`.
