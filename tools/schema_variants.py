#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
# Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
"""Builds Anki packages whose `notes` table is declared in unusual ways and checks
that Funki still imports every card.  Needs `pip install anki`.

Usage: python tools/schema_variants.py target/debug/examples/anki_tool
"""
import json, os, shutil, sqlite3, subprocess, sys, tempfile, zipfile

from anki.collection import Collection

TOOL = os.path.abspath(sys.argv[1])
COLS = "id,guid,mid,mod,usn,tags,flds,sfld,csum,flags,data"
failures = []

VARIANTS = {
    "uppercase and quoted": 'CREATE TABLE "notes" ("id" INTEGER PRIMARY KEY NOT NULL, "guid" TEXT NOT NULL, "mid" INTEGER NOT NULL, "mod" INTEGER NOT NULL, "usn" INTEGER NOT NULL, "tags" TEXT NOT NULL, "flds" TEXT NOT NULL, "sfld" INTEGER NOT NULL, "csum" INTEGER NOT NULL, "flags" INTEGER NOT NULL, "data" TEXT NOT NULL)',
    "brackets and comments": "CREATE TABLE notes (\n [id] integer primary key, -- the id\n [guid] text not null, /* unique, base91 */ [mid] integer not null,\n mod integer not null, usn integer not null, tags text not null,\n flds text not null, sfld integer not null, csum integer not null,\n flags integer not null, data text not null)",
    "tabs and constraints": "CREATE TABLE notes (id\tinteger\tNOT NULL, guid\ttext\tnot null CHECK(length(guid) > 0), mid integer not null, mod integer not null, usn integer not null, tags text not null, flds text not null, sfld integer not null, csum integer not null, flags integer not null, data text not null, PRIMARY KEY (id), UNIQUE(guid))",
    "no guid column": "CREATE TABLE notes (id integer primary key, mid integer not null, mod integer not null, usn integer not null, tags text not null, flds text not null, sfld integer not null, csum integer not null, flags integer not null, data text not null)",
    "guid added later": None,   # built with ALTER TABLE below
    "empty guids": None,        # built by blanking guids
    "create table as select": None,
}

def make_collection(base):
    col = Collection(os.path.join(base, "c.anki2"))
    did = col.decks.id("Languages::Deutsch")
    for i in range(40):
        n = col.new_note(col.models.by_name("Basic"))
        n["Front"], n["Back"] = f"Wort {i} äöüß", f"word {i}"
        col.add_note(n, did)
    n = col.new_note(col.models.by_name("Cloze"))
    n["Text"] = "{{c1::Berlin}} ist die Hauptstadt von {{c2::Deutschland}}"
    col.add_note(n, did)
    col.close()
    return os.path.join(base, "c.anki2")

def rebuild(db_path, variant):
    db = sqlite3.connect(db_path)
    db.create_collation("unicase", lambda a, b: (a.lower() > b.lower()) - (a.lower() < b.lower()))
    rows = db.execute(f"select {COLS} from notes").fetchall()
    db.execute("drop table notes")
    sql = VARIANTS[variant]
    if variant == "guid added later":
        db.execute("create table notes (id integer primary key, mid integer not null, mod integer not null, usn integer not null, tags text not null, flds text not null, sfld integer not null, csum integer not null, flags integer not null, data text not null)")
        db.executemany("insert into notes (id,mid,mod,usn,tags,flds,sfld,csum,flags,data) values (?,?,?,?,?,?,?,?,?,?)", [r[:1] + r[2:] for r in rows])
        db.execute("alter table notes add column guid text")
    elif variant == "empty guids":
        db.execute(VARIANTS["uppercase and quoted"])
        db.executemany(f"insert into notes ({COLS}) values (?,?,?,?,?,?,?,?,?,?,?)", [(r[0], "") + r[2:] for r in rows])
    elif variant == "create table as select":
        db.execute("create table tmp_n (id integer primary key, guid text, mid integer, mod integer, usn integer, tags text, flds text, sfld integer, csum integer, flags integer, data text)")
        db.executemany(f"insert into tmp_n ({COLS}) values (?,?,?,?,?,?,?,?,?,?,?)", rows)
        db.execute("create table notes as select * from tmp_n")
        db.execute("drop table tmp_n")
    else:
        db.execute(sql)
        cols = COLS if "guid" in sql else COLS.replace("guid,", "")
        data = rows if "guid" in sql else [r[:1] + r[2:] for r in rows]
        marks = ",".join("?" * len(data[0]))
        db.executemany(f"insert into notes ({cols}) values ({marks})", data)
    db.commit()
    db.execute("vacuum")
    db.close()

def package(base, name):
    out = os.path.join(base, name + ".apkg")
    with zipfile.ZipFile(out, "w") as z:
        z.write(os.path.join(base, "v.anki2"), "collection.anki2")
        z.writestr("media", "{}")
    return out

with tempfile.TemporaryDirectory() as tmp:
    src = make_collection(tmp)
    for variant in VARIANTS:
        shutil.copy(src, os.path.join(tmp, "v.anki2"))
        rebuild(os.path.join(tmp, "v.anki2"), variant)
        pkg = package(tmp, "v")
        data = os.path.join(tmp, "data-" + variant.replace(" ", "_"))
        r = subprocess.run([TOOL, "import", pkg, data], capture_output=True, text=True)
        ok, detail = False, (r.stderr or r.stdout)[-300:]
        if r.returncode == 0:
            out = json.loads(r.stdout)
            n = len(out["cards"])
            ok, detail = n == 42, f"{n} cards (expected 42: 40 basic + 2 cloze)"
            # a second import must not duplicate
            r2 = subprocess.run([TOOL, "import", pkg, data], capture_output=True, text=True)
            again = json.loads(r2.stdout) if r2.returncode == 0 else {"added": -1}
            if again["added"] != 0:
                ok, detail = False, f"re-import added {again['added']} duplicates"
        print(("PASS " if ok else "FAIL ") + variant + ("" if ok else "  " + detail))
        if not ok:
            failures.append(variant)
print(f"{len(failures)} failure(s)")
sys.exit(1 if failures else 0)
