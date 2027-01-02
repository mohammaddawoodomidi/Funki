# Funki

Flashcards and notes for Windows and Linux. Study with **Pass** or **Repeat**, open and share `.apkg` decks (the Anki format), take tests, and grow your **Progress Tree**. Funki works offline; your data never leaves your computer.

<table>
<tr>
<td><img src="docs/screenshots/flashcards.png" alt="Flashcards, light theme" width="330"></td>
<td><img src="docs/screenshots/retention.png" alt="Retention, light theme" width="330"></td>
</tr>
<tr>
<td><img src="docs/screenshots/statistics.png" alt="Statistics, dark theme" width="330"></td>
<td><img src="docs/screenshots/progress-tree.png" alt="Progress Tree, dark theme" width="330"></td>
</tr>
</table>

## Download

Pick a file on the **Releases** page:

| System | File |
| --- | --- |
| Windows 10 / 11 | `Funki-…-windows-setup.exe` (installer) or `…-windows-portable.zip` (unzip and run) |
| Ubuntu / Debian | `funki_…_amd64.deb` (`sudo apt install ./funki_…_amd64.deb`) |
| Other Linux | `funki-…-linux-x86_64.tar.gz` (unpack and run `funki`) |

## Features

- **Study:** press Space to flip a card; Pass or Repeat. Repeated cards return after 3–10 other cards.
- **Learning method** (*Settings*): Funki's own rounds (default), the classic **SM-2**, or **FSRS** with a wanted-memory level. Pass counts as “Good” and Repeat as “Again”; each method keeps its own schedule, so switching deletes nothing.
- **`.apkg` decks:** import and export `.apkg` with pictures and sounds, including SVG pictures (with text) and Image Occlusion cards (rotated masks too). CSV import too. Review schedules start fresh. Funki never runs JavaScript, but hidden hints and answers behind a simple show/hide button become a *Show* button.
- **Create:** Markdown notes, turn text into cards, or paste many cards at once.
- **Retention** (one tab for remembering and testing): every card you have learned, from every deck: how many are learned and how many are left, how solid each memory is, quick random checks, a *rescue fading* round and a three-lives survival run. Below them, practice tests (multiple choice, typed or mixed answers, one deck or all decks) with answer key and history. Tests only ask cards you have already studied (cards you have not learned yet can still appear as wrong answers to choose from; **Settings → Tests** can allow asking them too, off by default). They follow your learning method: the ones it finds weakest come up more often (Funki: misses and time since seen; SM-2: learning, overdue, low-ease and lapsed cards; FSRS: lowest chance of recall against your retention goal), while an exam keeps a flatter, fairer mix, or an **exam**: a clock you set, flags for questions to come back to, a pass mark, and an exam you can leave and resume later. Typed answers ignore spaces and capitals and forgive a few wrong letters (up to three in a long answer) when the answer is close overall; numbers must be exact. You can overrule a miss yourself. Checks never change your schedules.
- **Goals, gems, milestone labels** (500 to 5,000 cards), **statistics**, and a **Progress Tree** you look after yourself: genuine study earns a daily watering (10 answers that really counted plus 2 minutes at the screen, or a good test), watered soil lets the tree take in the cards you learned as plant food, and a grown tree bears fruit (apple, orange, banana and more, chosen at random when your seed is planted) that you pick into a basket. Water, feeding and picking all play out as animations, and the sun and moon follow your computer's clock.
- **Decks:** three views, each top-level deck in its own soft colour (sub-decks share it), drag to reorder, fold sub-decks.
- **Message of the day** on the Flashcards tab: one per day, from built-in sentences and any you write yourself (hide it in Settings).
- **Look:** light/dark (title bar included), eleven soft colours (each theme remembers its own), a side bar that folds to icons, card text size (−20% / normal / +20%), English, German, Spanish, Turkish; Persian, Arabic and Hebrew decks display right to left.

## Keys

Study: `Space` flip · `←`/`1` Repeat · `→`/`2` Pass · `Z` undo · `E` edit · `Esc` leave · `F11` full screen. Tests: `1`–`4` choose · `Enter` next · `F` flag (exams).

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

MIT, copyright © 2026 MDO (see `LICENSE`, `NOTICE`, `AUTHORS`; cite with `CITATION.cff`; contribute with `CONTRIBUTING.md`). Releases include a `SHA256SUMS` file. Includes the Inter, Nunito and Vazirmatn fonts (SIL OFL) and Lucide icons (ISC); see `THIRD-PARTY-LICENSES.txt`.

## Names and trademarks

Anki and other product names are the property of their owners. Funki is an independent project, not affiliated with or endorsed by them; the names appear only to say which file formats Funki can read and write. Funki's scheduling methods are its own code: SM-2 is a published algorithm and FSRS is published under the MIT licence by the open-spaced-repetition project (see `THIRD-PARTY-LICENSES.txt`).
