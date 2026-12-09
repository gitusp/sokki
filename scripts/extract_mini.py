#!/usr/bin/env python3
"""Extracts the mini Mozc fixture that sokki-core's tests convert with.

Usage: python3 -I scripts/extract_mini.py <mozc-dir> [<out-dir>]

<mozc-dir> holds the files that `sokki dict build` downloads: id.def,
connection_single_column.txt, dictionary00.txt to dictionary09.txt,
segmenter.def and boundary.def. <out-dir> defaults to
crates/sokki-core/testdata/mini and must already hold sentences.txt.

The fixture keeps every dictionary entry whose reading is a substring of a
sentence, with its real cost. It renumbers the POS ids those entries use, plus
BOS/EOS and the noun that unknown words take, and keeps the matching
connection submatrix and the segmenter and boundary rules that can match a
kept POS. Dropping a rule that matches no kept POS cannot change which rule
matches first, so segmentation and penalties stay those of the full data.
"""

import os
import re
import struct
import sys

UNKNOWN_POS = "名詞,一般,*,*,*,*,*"


def read_lines(path):
    with open(path, encoding="utf-8") as f:
        return f.read().splitlines()


def rule_lines(path):
    return [l for l in read_lines(path) if len(l) > 0 and not l.startswith("#")]


def segmenter_matches(pattern, name):
    # gen_segmenter_code.py: `*` alone matches all; otherwise re.match.
    return pattern == "*" or re.match(pattern.replace("*", "[^,]+"), name)


def boundary_regexp(pattern):
    # gen_boundary_data.py PatternToRegexp.
    regexp = "^" + pattern.replace("*", "[^,]+")
    if not regexp.endswith(","):
        regexp += "(?:,|$)"
    return re.compile(regexp)


def main():
    if len(sys.argv) not in (2, 3):
        sys.exit(__doc__)
    mozc = sys.argv[1]
    here = os.path.dirname(os.path.abspath(__file__))
    out = sys.argv[2] if len(sys.argv) == 3 else os.path.join(
        here, "..", "crates", "sokki-core", "testdata", "mini")

    sentences = [l for l in read_lines(os.path.join(out, "sentences.txt"))
                 if l and not l.startswith("#")]
    substrings = {s[i:j] for s in sentences
                  for i in range(len(s)) for j in range(i + 1, len(s) + 1)}

    names = {}
    for line in read_lines(os.path.join(mozc, "id.def")):
        pos_id, name = line.split(" ", 1)
        names[int(pos_id)] = name

    entries = []
    for k in range(10):
        for line in read_lines(os.path.join(mozc, "dictionary%02d.txt" % k)):
            fields = line.split("\t")
            if fields[0] in substrings and len(fields) == 5:
                entries.append(fields)

    unknown = next(i for i, n in names.items() if n == UNKNOWN_POS)
    used = sorted({0, unknown} | {int(e[1]) for e in entries}
                  | {int(e[2]) for e in entries})
    new_id = {old: new for new, old in enumerate(used)}
    used_names = [names[i] for i in used]

    with open(os.path.join(out, "id.def"), "w", encoding="utf-8") as f:
        for i, old in enumerate(used):
            f.write("%d %s\n" % (i, names[old]))

    # The submatrix is binary, little-endian i16: the size N, then the N * N
    # costs in connection_single_column.txt order. As text it would be most
    # of the fixture.
    column = read_lines(os.path.join(mozc, "connection_single_column.txt"))
    size = int(column[0])
    costs = [len(used)] + [int(column[1 + rid * size + lid])
                           for rid in used for lid in used]
    with open(os.path.join(out, "connection.bin"), "wb") as f:
        f.write(struct.pack("<%dh" % len(costs), *costs))

    entries.sort(key=lambda e: (e[0], int(e[3]), e[4]))
    with open(os.path.join(out, "dictionary.txt"), "w", encoding="utf-8") as f:
        for reading, lid, rid, cost, surface in entries:
            f.write("%s\t%d\t%d\t%s\t%s\n" % (
                reading, new_id[int(lid)], new_id[int(rid)], cost, surface))

    with open(os.path.join(out, "segmenter.def"), "w", encoding="utf-8") as f:
        f.write("# Rules from Mozc src/data/rules/segmenter.def that match a"
                " kept POS.\n")
        for line in rule_lines(os.path.join(mozc, "segmenter.def")):
            left, right, result = line.split()
            if (any(segmenter_matches(left, n) for n in used_names)
                    and any(segmenter_matches(right, n) for n in used_names)):
                f.write("%s %s %s\n" % (left, right, result))

    with open(os.path.join(out, "boundary.def"), "w", encoding="utf-8") as f:
        f.write("# Rules from Mozc src/data/rules/boundary.def that match a"
                " kept POS.\n")
        for line in rule_lines(os.path.join(mozc, "boundary.def")):
            label, feature, cost = line.split()
            regexp = boundary_regexp(feature)
            if any(regexp.match(n) for n in used_names):
                f.write("%s %s %s\n" % (label, feature, cost))

    print("%d sentences, %d entries, %d POS ids" % (
        len(sentences), len(entries), len(used)))


if __name__ == "__main__":
    main()
