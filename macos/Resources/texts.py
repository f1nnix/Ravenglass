#!/usr/bin/env python3
"""Checks that every text in the code is translated.

    python3 macos/Resources/texts.py            says what is missing or unused
    python3 macos/Resources/texts.py --add      adds what is missing, without a translation

The texts are in Localizable.xcstrings: the English one is the key.
"""
import json, re, sys
from pathlib import Path

here = Path(__file__).parent
catalog = here / "Localizable.xcstrings"
data = json.loads(catalog.read_text()) if catalog.exists() else {"sourceLanguage": "en", "strings": {}, "version": "1.0"}
string = r'"((?:[^"\\]|\\.)*)"'
used = set()
for f in (here.parent / "Sources/Ravenglass").glob("*.swift"):
    text = f.read_text()
    for call in re.finditer(r'\b(?:tr|count|c)\(', text):
        # The key is the first argument; `a ? "x" : "y"` has two.
        depth, i = 1, call.end()
        while depth and i < len(text):
            if text[i] == '"':
                i = re.compile(string).match(text, i).end()
                continue
            depth += {"(": 1, ")": -1}.get(text[i], 0)
            if depth == 0 or (depth == 1 and text[i] == ","): break
            i += 1
        used |= {k.replace('\\"', '"') for k in re.findall(string, text[call.end():i])}
tokens = (here.parent / "Sources/Islands/Tokens.swift").read_text()
used |= set(re.findall(r'Island\.Theme\(id: "\w+", name: "(\w+)"', tokens))

def is_done(entry, lang):
    l = entry.get("localizations", {}).get(lang)
    return bool(l and (l.get("stringUnit", {}).get("value") or l.get("variations")))

strings = data["strings"]
missing = sorted(used - strings.keys())
unused = sorted(strings.keys() - used)
bare = sorted(k for k in used & strings.keys() if not is_done(strings[k], "ru") or ("%lld" in k and k.count("%") == 1 and not is_done(strings[k], "en")))
if "--add" in sys.argv:
    for k in missing: strings[k] = {}
    catalog.write_text(json.dumps(data, ensure_ascii=False, indent=2, sort_keys=True) + "\n")
for title, keys in [("Not in the catalog", missing), ("Not translated", bare), ("Not used", unused)]:
    if keys: print(f"{title}:\n  " + "\n  ".join(keys))
sys.exit(bool(missing or bare or unused))
