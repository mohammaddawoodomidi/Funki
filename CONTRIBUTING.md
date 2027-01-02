# Contributing to Funki

Thank you for helping. A few simple rules keep the ownership of the code clear.

1. **Licence.** Your change is released under the same MIT licence as the rest of Funki (see
   `LICENSE`). You keep the copyright in what you wrote.
2. **Sign off.** Add a `Signed-off-by: Your Name <you@example.com>` line to each commit
   (`git commit -s`). It states that you wrote the change or have the right to send it, as in the
   Developer Certificate of Origin 1.1 (https://developercertificate.org).
3. **No copied code.** Do not send code you did not write unless its licence is compatible with
   MIT and you name its source and licence in the pull request.
4. **AI help.** If a tool wrote a large part of your change, say so in the pull request.
5. **Headers.** Every source file starts with the two-line notice already used in `src/`:
   `SPDX-License-Identifier: MIT` and the copyright line. `python tools/check_repo.py` checks this.
6. **Before sending.** Run `cargo test` and `python tools/check_repo.py`.

Contributors are listed in `AUTHORS`.
