# How Funki keeps its rewards honest

Funki runs on your computer and keeps its data in plain files. Gems, milestone labels, streaks and the Progress Tree are meant to motivate **you**. Nothing here is a competition, and no server checks anything.

## What Funki does

- **A real answer takes time.** A Pass or Repeat earns a gem and counts toward a study day only if the card was on screen for at least 1.5 seconds. A Pass also needs the card to have been flipped. Held-down keys are ignored.
- **A study day needs 3 real answers.** Streaks and the tree's watering count only days with at least 3 such answers, or a test of at least 3 questions that took at least 2 seconds per question.
- **Rewards follow study time.** The number of rewarded answers in a day is limited by the time spent studying (plus a small allowance), and by a daily cap.
- **One credit per card.** A card counts toward milestones once, and copies of the same content count once.
- **Clock set back.** A day more than one day before the newest day with real study earns nothing. The milestone log also notices a clock that jumps back.
- **Tamper-evident log.** The milestone file is a hash chain; if it is edited, Funki notices and says so instead of silently accepting it.
- **Messages are cleaned.** Your own daily messages are stored as plain single-line text of limited length, so a damaged or hand-edited file cannot inject control characters.

Answers that are too fast are still recorded as card progress. They just do not earn rewards.

## What it cannot do

- Someone who edits their own files, or the program, can give themselves anything. The hash chain shows tampering; it does not prevent it.
- A clock moved **forward** cannot be told apart from real time passing (for example after a laptop wakes from sleep), so it is not blocked. Each faked day still needs 3 real-looking answers.
- Without a server there is no way to prove study happened. These checks make casual cheating tedious, not impossible.

If you share a computer or want proof for other people, Funki is the wrong tool for that; use it as a personal study aid.
