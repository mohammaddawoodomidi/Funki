#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
# Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
"""Checks that Funki finds media files whose stored name is spelled differently
from the name used in the card (Unicode form, capitals, %-escapes, &amp;).
Needs `pip install anki`.

Usage: python tools/media_names.py target/debug/examples/anki_tool
"""
import json, os, subprocess, sys, tempfile, unicodedata, wave, zipfile

from anki.collection import Collection, ExportAnkiPackageOptions

TOOL = os.path.abspath(sys.argv[1])
failures = []


def wav(path, freq):
    import math, struct
    with wave.open(path, "wb") as w:
        w.setnchannels(1); w.setsampwidth(2); w.setframerate(8000)
        w.writeframes(b"".join(struct.pack("<h", int(8000 * math.sin(i * freq))) for i in range(800)))


# card name (as written in the note) -> spelling stored in the package
CASES = {
    "größe.wav": unicodedata.normalize("NFD", "größe.wav"),
    "hund.wav": "HUND.WAV",
    "a b.wav": "a%20b.wav",
    "café.wav": unicodedata.normalize("NFD", "café.wav"),
    "plain.wav": "plain.wav",
}

with tempfile.TemporaryDirectory() as tmp:
    col = Collection(os.path.join(tmp, "c.anki2"))
    did = col.decks.id("Media::Names")
    for i, name in enumerate(CASES):
        src = os.path.join(tmp, name)
        wav(src, 0.05 + i * 0.01)
        col.media.add_file(src)
        n = col.new_note(col.models.by_name("Basic"))
        n["Front"], n["Back"] = f"card {i}", f"answer {i} [sound:{name}]"
        col.add_note(n, did)
    pkg = os.path.join(tmp, "m.apkg")
    col.export_anki_package(out_path=pkg, limit=None,
        options=ExportAnkiPackageOptions(with_scheduling=False, with_media=True, with_deck_configs=False, legacy=True))
    col.close()
    # rewrite the media manifest with the awkward spellings
    odd = os.path.join(tmp, "odd.apkg")
    with zipfile.ZipFile(pkg) as zin, zipfile.ZipFile(odd, "w") as zout:
        for item in zin.infolist():
            data = zin.read(item.filename)
            if item.filename == "media":
                manifest = json.loads(data)
                manifest = {k: CASES.get(unicodedata.normalize("NFC", v), v) for k, v in manifest.items()}
                data = json.dumps(manifest).encode()
            zout.writestr(item, data)
    data_dir = os.path.join(tmp, "lib")
    r = subprocess.run([TOOL, "import", odd, data_dir], capture_output=True, text=True)
    if r.returncode:
        raise SystemExit("import failed: " + r.stderr)
    out = json.loads(r.stdout)
    media_dir = None
    for root, dirs, files in os.walk(data_dir):
        if os.path.basename(root) == "media":
            media_dir = root
    present = set(os.listdir(media_dir)) if media_dir else set()
    present_nfc = {unicodedata.normalize("NFC", p) for p in present}
    for name in CASES:
        ok = name in present_nfc
        print(("PASS " if ok else "FAIL ") + f"sound reachable as written: {name!r}")
        if not ok:
            failures.append(name)
    print("media dir:", sorted(present), "warnings:", out["warnings"])
print(f"{len(failures)} failure(s)")
sys.exit(1 if failures else 0)
