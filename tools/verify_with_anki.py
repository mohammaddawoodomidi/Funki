#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
# Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
"""Compatibility test against the official Anki library (`pip install anki`).

1. Packages exported by real Anki (all three layouts) must import into Funki.
2. Packages exported by Funki must import into real Anki, with media.
3. Re-importing into either side must not create duplicates.

Usage: python tools/verify_with_anki.py target/debug/examples/anki_tool
"""
import json, os, sqlite3, subprocess, sys, tempfile, zipfile

from anki.collection import Collection, ExportAnkiPackageOptions
from anki.import_export_pb2 import ImportAnkiPackageRequest, ImportAnkiPackageOptions

TOOL = os.path.abspath(sys.argv[1])
failures = []


def check(name, ok, detail=""):
    print(("PASS " if ok else "FAIL ") + name + ("" if ok else f"  {detail}"))
    if not ok:
        failures.append(name)


def tool(*args):
    r = subprocess.run([TOOL, *args], capture_output=True, text=True)
    if r.returncode:
        raise SystemExit(f"anki_tool {args} failed: {r.stderr}")
    return json.loads(r.stdout) if r.stdout.strip() else None


def make_source(base):
    col = Collection(os.path.join(base, "src.anki2"))
    did = col.decks.id("Lang::French")
    basic = col.models.by_name("Basic")
    for i in range(1500):
        n = col.new_note(basic)
        n["Front"] = f"mot{i} <b>é</b>"
        n["Back"] = f"word{i} " + ("long " * (4000 if i % 250 == 5 else 3))
        if i == 1:
            n["Back"] = 'cat<br><img src="cat.png">[sound:meow.mp3]'
        n.tags = ["t1"]
        col.add_note(n, did)
    n = col.new_note(col.models.by_name("Cloze"))
    n["Text"] = "{{c1::Paris::city}} is in {{c2::France}}"
    n["Back Extra"] = "geo"
    col.add_note(n, did)
    n = col.new_note(col.models.by_name("Basic (and reversed card)"))
    n["Front"], n["Back"] = "un", "one"
    col.add_note(n, did)
    # Random Anki guids may end like this; force it so the case is always covered.
    first = col.find_notes('"mot7 *"')[0]
    col.db.execute("update notes set guid = ? where id = ?", "Zz9~7", first)
    for name, data in (("cat.png", b"\x89PNG fake"), ("meow.mp3", b"ID3 fake")):
        open(os.path.join(col.media.dir(), name), "wb").write(data)
    return col


with tempfile.TemporaryDirectory() as tmp:
    col = make_source(tmp)
    # One note is "Basic (and reversed card)": Funki merges its reversed twin into one flipping card.
    expected_cards = col.card_count() - 1
    packages = {}
    for label, legacy in (("legacy", True), ("latest", False)):
        packages[label] = os.path.join(tmp, f"{label}.apkg")
        col.export_anki_package(
            out_path=packages[label], limit=None,
            options=ExportAnkiPackageOptions(with_scheduling=True, with_media=True,
                                             with_deck_configs=True, legacy=legacy))
    for label, legacy in (("colpkg-latest", False), ("colpkg-legacy", True)):
        packages[label] = os.path.join(tmp, f"{label}.colpkg")
        col.export_collection_package(packages[label], include_media=True, legacy=legacy)
        col.reopen()
    col.close()

    # --- Anki -> Funki ---
    for label, path in packages.items():
        data = os.path.join(tmp, "funki-" + label)
        out = tool("import", path, data)
        cards = out["cards"]
        check(f"{label}: all {expected_cards} cards imported", len(cards) == expected_cards,
              f"got {len(cards)} warnings={out['warnings']}")
        fronts = {c["front"] for c in cards}
        check(f"{label}: sub-deck name kept", {c["deck"] for c in cards} == {"Lang::French"},
              str({c['deck'] for c in cards}))
        check(f"{label}: cloze rendered",
              '<span class="cloze">[city]</span> is in France' in fronts
              and 'Paris is in <span class="cloze">[...]</span>' in fronts)
        check(f"{label}: reversed twin merged, not shown as a second card", "un" in fronts and "one" not in fronts)
        long = [c for c in cards if c["front"].startswith("mot5 ")]
        check(f"{label}: long (overflow page) field intact",
              len(long) == 1 and long[0]["back"].count("long") == 4000)
        media = sorted(os.listdir(os.path.join(data, "media")))
        check(f"{label}: media unpacked", media == ["cat.png", "meow.mp3"], str(media))
        check(f"{label}: media bytes exact",
              open(os.path.join(data, "media", "cat.png"), "rb").read() == b"\x89PNG fake")
        again = tool("import", path, data)
        check(f"{label}: re-import adds nothing",
              again["added"] == 0 and len(again["cards"]) == expected_cards, str(again["added"]))

    # --- Funki -> Anki ---
    for count in (1, 3, 40, 700, 12000):
        data = os.path.join(tmp, f"sample{count}")
        tool("sample", data, str(count))
        pkg = os.path.join(tmp, f"funki{count}.apkg")
        summary = tool("export", data, "Sample", pkg)
        with zipfile.ZipFile(pkg) as z:
            raw = z.read("collection.anki2")
        dbfile = os.path.join(tmp, f"check{count}.db")
        open(dbfile, "wb").write(raw)
        db = sqlite3.connect(dbfile)
        result = db.execute("pragma integrity_check").fetchall()
        check(f"export {count}: SQLite integrity_check", result == [("ok",)], str(result[:4]))
        # Make SQLite use the indexes Funki built.
        n = db.execute("select count(*) from cards indexed by ix_cards_sched where did > 0").fetchone()[0]
        check(f"export {count}: indexed row count", n == count, str(n))
        db.close()

        target = Collection(os.path.join(tmp, f"target{count}.anki2"))
        request = ImportAnkiPackageRequest(package_path=pkg, options=ImportAnkiPackageOptions())
        target.import_anki_package(request)
        check(f"export {count}: real Anki imports every card", target.card_count() == count,
              str(target.card_count()))
        check(f"export {count}: deck hierarchy", target.decks.id_for_name("Sample::Words") is not None)
        note = target.get_note(target.find_notes('"term 0 ünïcødé 漢字"')[0])
        check(f"export {count}: fields and media reference",
              "meaning 0" in note.fields[1] and "dot.png" in note.fields[1])
        check(f"export {count}: media file arrives",
              os.path.exists(os.path.join(target.media.dir(), "dot.png")) and summary["media"] == 1)
        target.import_anki_package(request)
        check(f"export {count}: Anki re-import has no duplicates", target.card_count() == count)
        _, ok = target.fix_integrity()
        check(f"export {count}: Anki database check", ok)
        target.close()

    # --- Funki -> Funki, including sibling cards that share a guid ---
    shared = os.path.join(tmp, "shared.apkg")
    tool("export", os.path.join(tmp, "funki-latest"), "Lang", shared)
    out = tool("import", shared, os.path.join(tmp, "friend"))
    check("Funki round trip keeps every card", len(out["cards"]) == expected_cards, str(len(out["cards"])))
    out = tool("import", shared, os.path.join(tmp, "funki-latest"))
    check("importing your own export adds nothing", out["added"] == 0, str(out["added"]))
    target = Collection(os.path.join(tmp, "sib.anki2"))
    target.import_anki_package(ImportAnkiPackageRequest(package_path=shared, options=ImportAnkiPackageOptions()))
    check("sibling cards survive into Anki", target.card_count() == expected_cards, str(target.card_count()))
    target.close()

    # --- SQLite reader against databases written by real SQLite ---
    for page in (512, 1024, 4096, 65536):
        path = os.path.join(tmp, f"fuzz{page}.db")
        db = sqlite3.connect(path)
        db.execute(f"pragma page_size={page}")
        db.execute("create table a (id integer primary key, t text, b blob, r real, n integer)")
        db.execute("create table w (k text, o integer, v text, x blob, primary key (k, o)) without rowid")
        for i in range(3000):
            size = (i * 37) % 3000 if i % 11 == 0 else i % 40
            if i % 701 == 0:
                size = 200_000
            db.execute("insert into a values (?,?,?,?,?)",
                       (i * 3 - 50, "é" * size, bytes([i % 256]) * (size % 90), i / 7, -(2 ** (i % 62))))
            db.execute("insert into w values (?,?,?,?)", (f"key{i % 97:03}", i, "v" * size, None))
        db.commit()
        want = {
            "a": [list(r) for r in db.execute("select * from a order by id")],
            "w": [list(r) for r in db.execute("select * from w order by k, o")],
        }
        db.close()
        r = subprocess.run([TOOL, "dump", path], input="a w", capture_output=True, text=True)
        got = json.loads(r.stdout) if r.returncode == 0 else {"a": [], "w": []}
        for row in got["a"]:
            row[2] = bytes(row[2]["blob"]) if isinstance(row[2], dict) else row[2]
        for t in ("a", "w"):
            same = len(got[t]) == len(want[t]) and all(
                all(x == y or (isinstance(y, float) and abs(x - y) < 1e-9) for x, y in zip(g, w))
                for g, w in zip(got[t], want[t]))
            check(f"reader: page size {page}, table {t} identical", same, r.stderr[:300])

print(f"\n{len(failures)} failure(s)")
sys.exit(1 if failures else 0)
