#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
# Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
"""Regenerate every icon from assets/icon-source.png.  Needs Pillow."""
import pathlib
from PIL import Image

root = pathlib.Path(__file__).resolve().parent.parent
src = Image.open(root / "assets" / "icon-source.png").convert("RGBA")
out = root / "assets" / "icons"
out.mkdir(parents=True, exist_ok=True)
for s in (16, 22, 24, 32, 48, 64, 128, 256, 512):
    src.resize((s, s), Image.LANCZOS).save(out / f"{s}.png", optimize=True)
# Windows: one .ico holding every size the shell asks for (title bar, taskbar,
# Alt+Tab, Explorer views, high-DPI scaling).
ico_sizes = [16, 20, 24, 30, 32, 36, 40, 48, 60, 64, 72, 96, 128, 256]
frames = [src.resize((s, s), Image.LANCZOS) for s in ico_sizes]
frames[-1].save(out / "funki.ico", format="ICO",
                sizes=[(s, s) for s in ico_sizes], append_images=frames[:-1])
print("icons written to", out)
