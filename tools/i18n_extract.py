#!/usr/bin/env python3
"""Collect every English UI string into crates/rsoverlay-ui/i18n/keys.txt.

Strings are found as:
  - the literal argument of tr("…") / tf("…", …) (any path prefix),
  - card captions: card_header(…, "Caption", …), card_title("…"),
  - search entries: card("Title", "Where › It › Lives", …),
  - every literal on a line marked `// i18n: keys` or `// i18n: ids`
    (const tables translated where they're shown).

Usage:
  python tools/i18n_extract.py            # rewrite keys.txt, report coverage
  python tools/i18n_extract.py --missing de-DE   # print keys de-DE lacks
"""
import glob
import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
I18N = os.path.join(ROOT, 'crates', 'rsoverlay-ui', 'i18n')
SOURCES = glob.glob(os.path.join(ROOT, 'crates', 'rsoverlay-ui', 'src', '**', '*.rs'), recursive=True) \
    + glob.glob(os.path.join(ROOT, 'crates', 'rsoverlay-app', 'src', '*.rs'))
LIT = r'"((?:[^"\\]|\\.)*)"'
CALLS = [
    re.compile(r'\btr\(\s*' + LIT),
    re.compile(r'\btf\(\s*' + LIT),
    re.compile(r'\bcard_header\([^,]+,[^,]+,\s*' + LIT),
    re.compile(r'\bcard_title\(\s*' + LIT),
]
SEARCH_CARD = re.compile(r'\bcard\(\s*' + LIT + r'\s*,\s*' + LIT)
MARKED = re.compile(r'//\s*i18n:\s*(keys|ids)')


def rust_unescape(s):
    s = re.sub(r'\\u\{([0-9a-fA-F]+)\}', lambda m: chr(int(m.group(1), 16)), s)
    return s.replace('\\"', '"').replace("\\'", "'").replace('\\n', '\n').replace('\\t', '\t').replace('\\\\', '\\')


def tsv_escape(s):
    return s.replace('\\', '\\\\').replace('\t', '\\t').replace('\n', '\\n')


def strip_tests(src):
    """Drop #[cfg(test)] modules (their strings aren't UI)."""
    out, i = [], 0
    for m in re.finditer(r'#\[cfg\(test\)\]\s*\n\s*(pub(\(crate\))? )?mod [^{]*\{', src):
        if m.start() < i:
            continue
        out.append(src[i:m.start()])
        depth, j = 1, m.end()
        while j < len(src) and depth:
            if src[j] == '"':
                j += 1
                while j < len(src) and src[j] != '"':
                    j += 2 if src[j] == '\\' else 1
            elif src[j] == '{':
                depth += 1
            elif src[j] == '}':
                depth -= 1
            j += 1
        i = j
    out.append(src[i:])
    return ''.join(out)


def collect():
    keys = set()
    for path in SOURCES:
        src = strip_tests(open(path, encoding='utf-8').read())
        # Join string continuations ("…\<newline>   …") into one literal.
        src = re.sub(r'\\\n\s*', '', src)
        for rx in CALLS:
            keys.update(rust_unescape(m.group(1)) for m in rx.finditer(src))
        if path.endswith('search.rs'):
            for m in SEARCH_CARD.finditer(src):
                keys.add(rust_unescape(m.group(1)))
                keys.update(rust_unescape(p) for p in m.group(2).split(' › '))
        for line in src.split('\n'):
            if MARKED.search(line):
                code = line.split('//')[0]
                lits = [m.group(1) for m in re.finditer(LIT, code) if '{}' not in m.group(1)]
                slug = re.compile(r'^[a-z0-9-]+$')
                # ("slug", "Label") tables: the slugs are ids, not text.
                if any(not slug.match(x) for x in lits):
                    lits = [x for x in lits if not slug.match(x)]
                keys.update(rust_unescape(x) for x in lits)
    return sorted(k for k in keys if re.search(r'[A-Za-z]', k))


def load(tag):
    path = os.path.join(I18N, tag + '.tsv')
    out = {}
    for line in open(path, encoding='utf-8').read().split('\n'):
        if line.startswith('#') or '\t' not in line:
            continue
        en, tr = line.split('\t', 1)
        if tr:
            out[en] = tr
    return out


def main():
    keys = collect()
    with open(os.path.join(I18N, 'keys.txt'), 'w', encoding='utf-8', newline='\n') as f:
        f.write('\n'.join(tsv_escape(k) for k in keys) + '\n')
    escaped = [tsv_escape(k) for k in keys]
    if len(sys.argv) > 2 and sys.argv[1] == '--missing':
        have = load(sys.argv[2])
        sys.stdout.reconfigure(encoding='utf-8')
        for k in escaped:
            if k not in have:
                print(k)
        return
    print('%d keys' % len(keys))
    for tsv in sorted(glob.glob(os.path.join(I18N, '*.tsv'))):
        tag = os.path.basename(tsv)[:-4]
        have = load(tag)
        done = sum(k in have for k in escaped)
        stale = [k for k in have if k not in set(escaped)]
        print('%s: %d/%d translated, %d stale' % (tag, done, len(keys), len(stale)))


if __name__ == '__main__':
    main()
