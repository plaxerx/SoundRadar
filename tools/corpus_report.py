"""Score the PUBG profile against labelled clips and build weapon signatures.

Input is the JSON-lines output of `cargo run --example corpus`. Labels come
from file names (see LABELS). Prints:

  1. Per group: how many detected sounds each rule category caught, so a rule
     that misses real gunshots (or fires on reloads) shows up as a number.
  2. Feature percentiles per group, to set rule thresholds from data.
  3. Leave-one-file-out signature accuracy per weapon class.

With --signatures OUT.json it also writes signatures in the profile format,
one per weapon class (and suppressed variant), built from every file.

    python tools/corpus_report.py sounds.jsonl [--signatures sigs.json]

Only sounds within 12 dB of each file's loudest count as "shots"; quieter
ones in a gun clip are mostly echoes, casings and tails. Those are reported
separately rather than silently dropped.
"""

import json
import re
import sys
import time
from collections import Counter, defaultdict

# File-name patterns → label. First match wins. Weapon classes follow PUBG's
# own classes; LMGs (M249, DP-28) are grouped with assault rifles, the closest
# category the profile has.
LABELS = [
    (r"soundtrack|ost", None),  # music: ignored
    (r"reload|quickdraw", "not_gun"),
    (r"honk|dacia|pan ", "not_gun"),
    (r"flare|crossbow", None),  # neither a firearm class nor a non-gun sound
    (r"awm|kar|karabiner|m24(?!9)|win94", "gun_sr"),
    (r"mini.?14|mk14|sks|slr|qbu|vss", "gun_dmr"),
    (r"ump|uzi|vector|tommy", "gun_smg"),
    (r"s12k|s1897|s686|sawed", "gun_shotgun"),
    (r"p18c|p1911|p92|r1895|r45", "gun_pistol"),
    (r"akm|aug|beryl|groza|m16|m416|scar|qbz|mk47|m249|dp28", "gun_ar"),
]

GUN = {"gun_ar", "gun_dmr", "gun_sr", "gun_smg", "gun_shotgun", "gun_pistol"}
GUN_CATS = GUN | {"gunfire"}
FEATURES = ["levelDbfs", "attackDb", "decayDb", "centroidHz", "lfRatio",
            "hfRatio", "flatness", "diffuse", "bands"]


def label_of(name):
    n = name.lower()
    for pat, lab in LABELS:
        if re.search(pat, n):
            return lab
    return None


def suppressed(name):
    return "suppressed" in name.lower()


def pct(vals, p):
    v = sorted(vals)
    if not v:
        return float("nan")
    return v[min(len(v) - 1, int(p / 100 * len(v)))]


def cosine(a, b):
    dot = sum(x * y for x, y in zip(a, b))
    na = sum(x * x for x in a) ** 0.5
    nb = sum(y * y for y in b) ** 0.5
    return dot / (na * nb) if na > 1e-9 and nb > 1e-9 else 0.0


def median(vals):
    v = sorted(vals)
    return v[len(v) // 2]


def summarize(events):
    shapes = [e["features"]["shape"] for e in events]
    return {
        "shape": [median([s[b] for s in shapes]) for b in range(len(shapes[0]))],
        "decayDb": median([e["features"]["decayDb"] for e in events]),
        "attackDb": median([e["features"]["attackDb"] for e in events]),
        "centroidHz": median([e["features"]["centroidHz"] for e in events]),
        "examples": len(events),
    }


def main():
    args = sys.argv[1:]
    if not args:
        print(__doc__)
        sys.exit(2)
    sig_out = None
    if "--signatures" in args:
        i = args.index("--signatures")
        sig_out = args[i + 1]
        del args[i:i + 2]

    by_file = defaultdict(list)
    sustained = {}
    for line in open(args[0], encoding="utf-8"):
        line = line.strip()
        if line:
            d = json.loads(line)
            if "event" in d:
                by_file[d["file"]].append(d)
            elif "sustainedVisibleFrac" in d:
                sustained[d["file"]] = d

    shots = defaultdict(list)  # label -> [(file, event, category)]
    quiet = Counter()
    unlabelled = []
    files_per_label = Counter()
    for f, rows in by_file.items():
        lab = label_of(f)
        if lab is None:
            unlabelled.append(f)
            continue
        files_per_label[lab] += 1
        loudest = max(r["event"]["features"]["levelDbfs"] for r in rows)
        for r in rows:
            if r["event"]["features"]["levelDbfs"] >= loudest - 12:
                shots[lab].append((f, r["event"], r["category"]))
            else:
                quiet[lab] += 1

    print("== 1. What the current rules call each group ==")
    for lab in sorted(shots):
        cats = Counter(c for _, _, c in shots[lab])
        n = sum(cats.values())
        gunlike = sum(v for k, v in cats.items() if k in GUN_CATS)
        head = "gun-like" if lab in GUN else "gun-like (false alarms)"
        print(f"{lab:12} {files_per_label[lab]:3} files {n:5} sounds  "
              f"{head}: {gunlike / max(n, 1):5.1%}  "
              + "  ".join(f"{k}={v}" for k, v in cats.most_common()))
        if quiet[lab]:
            print(f"{'':12} (+{quiet[lab]} quieter sounds >12 dB under the file's loudest, not scored)")
    if unlabelled:
        print("ignored (no label):", ", ".join(sorted(unlabelled)))

    if sustained:
        print("\n== 1b. Sustained (green) layer: share of clip time it is visible ==")
        per = defaultdict(list)
        for f, d in sustained.items():
            lab = label_of(f)
            if lab is not None:
                per["guns (echo bleed)" if lab in GUN else lab].append(d)
        for k, ds in sorted(per.items()):
            fr = [d["sustainedVisibleFrac"] for d in ds]
            print(f"{k:18} {len(ds):3} files  mean {sum(fr) / len(fr):6.1%}  "
                  f"worst {max(fr):6.1%}  files with any green: {sum(1 for x in fr if x > 0)}")

    print("\n== 2. Feature percentiles (p5 / p25 / median / p75 / p95) ==")
    groups = {"all guns": [e for lab in GUN for _, e, _ in shots.get(lab, [])],
              "not_gun": [e for _, e, _ in shots.get("not_gun", [])]}
    for name, evs in groups.items():
        print(f"-- {name} ({len(evs)} sounds)")
        for k in FEATURES:
            v = [e["features"][k] for e in evs]
            if v:
                print(f"   {k:11} " + " / ".join(f"{pct(v, p):8.2f}" for p in (5, 25, 50, 75, 95)))

    print("\n== 3. Signature accuracy, leave one file out ==")
    classes = sorted(lab for lab in shots if lab in GUN)
    confusion = defaultdict(Counter)
    for lab in classes:
        for test_file in sorted({f for f, _, _ in shots[lab]}):
            sigs = {}
            for c in classes:
                train = [e for f, e, _ in shots[c] if f != test_file]
                if train:
                    sigs[c] = summarize(train)["shape"]
            for f, e, _ in shots[lab]:
                if f != test_file:
                    continue
                best = max(sigs, key=lambda c: cosine(sigs[c], e["features"]["shape"]))
                confusion[lab][best] += 1
    print("true \\ predicted  " + "  ".join(f"{c[4:]:>8}" for c in classes) + "   accuracy")
    total_ok = total = 0
    for lab in classes:
        row = confusion[lab]
        n = sum(row.values())
        ok = row[lab]
        total_ok += ok
        total += n
        print(f"{lab[4:]:>16}  " + "  ".join(f"{row[c]:8}" for c in classes) + f"   {ok / max(n, 1):6.1%}")
    print(f"overall {total_ok / max(total, 1):.1%} of {total} shots")

    if sig_out:
        out = []
        now = int(time.time())
        for lab in classes:
            for sup in (False, True):
                evs = [e for f, e, _ in shots[lab] if suppressed(f) == sup]
                if len(evs) < 5:
                    continue
                s = summarize(evs)
                name = lab[4:].upper() + (" suppressed" if sup else "") + " (wiki)"
                out.append({
                    "id": f"wiki-{lab}-{'sup' if sup else 'open'}",
                    "category": lab,
                    "name": name,
                    "shape": [round(x, 3) for x in s["shape"]],
                    "decayDb": round(s["decayDb"], 2),
                    "attackDb": round(s["attackDb"], 2),
                    "centroidHz": round(s["centroidHz"], 1),
                    "examples": s["examples"],
                    "createdUnix": now,
                })
        with open(sig_out, "w", encoding="utf-8") as fh:
            json.dump(out, fh, indent=2)
        print(f"\nwrote {len(out)} signatures to {sig_out}")


if __name__ == "__main__":
    main()
