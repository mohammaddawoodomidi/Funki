#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
# Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
"""Exports one deck containing every stock Anki note type (plus a few awkward
custom ones) and shows how Funki imports it.  Needs `pip install anki` and Pillow.

Usage: python tools/note_types.py target/debug/examples/anki_tool [outdir]
"""
import json, os, subprocess, sys, tempfile

from anki.collection import Collection, ExportAnkiPackageOptions

TOOL = os.path.abspath(sys.argv[1])
OUT = sys.argv[2] if len(sys.argv) > 2 else None


def make_png(path):
    from PIL import Image, ImageDraw
    im = Image.new("RGB", (400, 300), (200, 220, 255))
    d = ImageDraw.Draw(im)
    d.rectangle((50, 50, 150, 120), fill=(255, 180, 120))
    d.ellipse((220, 150, 330, 250), fill=(120, 200, 150))
    im.save(path)


with tempfile.TemporaryDirectory() as tmp:
    col = Collection(os.path.join(tmp, "c.anki2"))
    did = col.decks.id("Mixed::Types")
    add = lambda name, fields, tags=None: (lambda n: ([n.__setitem__(k, v) for k, v in fields.items()], col.add_note(n, did)))(col.new_note(col.models.by_name(name)))
    add("Basic", {"Front": "Hund", "Back": "dog"})
    add("Basic (and reversed card)", {"Front": "Katze", "Back": "cat"})
    add("Basic (optional reversed card)", {"Front": "Maus", "Back": "mouse", "Add Reverse": "y"})
    add("Basic (optional reversed card)", {"Front": "Pferd", "Back": "horse", "Add Reverse": ""})
    add("Basic (type in the answer)", {"Front": "Haus", "Back": "house"})
    add("Cloze", {"Text": "Die {{c1::Hauptstadt::city}} von {{c2::Frankreich}} ist {{c1::Paris}}", "Back Extra": "geo"})
    add("Basic", {"Front": "Formula \\(x^2 + y^2\\) and <table><tr><td>a</td><td>b</td></tr></table>",
                  "Back": "<ul><li>one</li><li>two</li></ul><div>H<sub>2</sub>O &amp; &eacute;&nbsp;&#x4e2d;&#25991;</div>"})
    add("Basic", {"Front": "日本語 العربية Ελληνικά Русский हिन्दी ไทย 한국어", "Back": "<ruby>漢字<rt>かんじ</rt></ruby> עברית ɛɑθ ✓ ★ 😀"})
    # Image occlusion
    png = os.path.join(tmp, "map.png")
    make_png(png)
    io = col.models.by_name("Image Occlusion")
    occ = "{{c1::image-occlusion:rect:left=.125:top=.1667:width=.25:height=.2333:oi=1}}{{c2::image-occlusion:ellipse:left=.55:top=.5:rx=.1375:ry=.1833:oi=1}}"
    col.add_image_occlusion_note(io["id"], png, occ, "World map", "extra notes", ["geo"])
    # a custom type with a conditional field and a hint
    m = col.models.new("Custom vocab")
    for f in ("Word", "Meaning", "Example", "Audio"):
        col.models.add_field(m, col.models.new_field(f))
    t = col.models.new_template("Card 1")
    t["qfmt"] = "<div class=w>{{Word}}</div>{{hint:Example}}{{#Audio}}{{Audio}}{{/Audio}}"
    t["afmt"] = "{{FrontSide}}<hr id=answer>{{Meaning}}{{#Example}}<br><i>{{Example}}</i>{{/Example}}"
    col.models.add_template(m, t)
    col.models.add(m)
    n = col.new_note(col.models.by_name("Custom vocab"))
    n["Word"], n["Meaning"], n["Example"] = "Apfel", "apple", "Ein Apfel am Tag"
    col.add_note(n, did)
    n = col.new_note(col.models.by_name("Custom vocab"))
    n["Word"], n["Meaning"] = "Birne", "pear"
    col.add_note(n, did)
    pkgs = {}
    for label, legacy in (("legacy", True), ("latest", False)):
        pkgs[label] = os.path.join(tmp, label + ".apkg")
        col.export_anki_package(out_path=pkgs[label], limit=None,
            options=ExportAnkiPackageOptions(with_scheduling=False, with_media=True, with_deck_configs=False, legacy=legacy))
    total = col.card_count()
    col.close()
    for label, pkg in pkgs.items():
        r = subprocess.run([TOOL, "import", pkg, os.path.join(tmp, "f-" + label)], capture_output=True, text=True)
        if r.returncode:
            print(label, "FAILED:", r.stderr or r.stdout)
            continue
        out = json.loads(r.stdout)
        print(f"== {label}: {len(out['cards'])} of {total} Anki cards imported; warnings={out['warnings']}")
        for c in out["cards"]:
            print("  F:", repr(c["front"])[:150])
            print("  B:", repr(c["back"])[:150])
        if OUT:
            os.makedirs(OUT, exist_ok=True)
            os.system(f"cp {pkg} {OUT}/")
