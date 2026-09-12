"""Score the real analyzer against a corpus built by build_corpus.py.

    python tools/tuning/evaluate.py <label> [--corpus DIR] [--replay PATH] [key=value ...]

Runs the `replay` example (the same DSP as the live app) over every clip, then
measures against the independent reference transients:

  onsets/min        how busy the onset stream is
  precision         share of onsets with a real transient nearby
  recall / lift     share of real transients that produced an onset, and how
                    far that sits above chance. Chance is the same onset stream
                    scored against time-shifted transients: a detector that
                    fires constantly "hits" everything, so only lift is real.
  faint / far       recall for faint (>= 20 dB below loudest) and LF-only
                    (distant) transients. Compare these only between runs with
                    similar lift; raw recall rewards firing constantly.
  bearing error     angle between the onset's bearing and the transient's own
                    broadband stereo pan; within 7.5 deg is a 1/24-circle mark
  marks, spread     distinct bearings per frame and their angular spread
  jitter            frame-to-frame wobble of one tracked source
  green share       share of marks drawn in the sustained/ambient layer

Build the tool first:
    cargo build --release --example replay   (in src-tauri)
Override keys: sensitivity, ambient_filter, self_filter, faint_boost,
rear_bias, comms_filter, low_gain, mid_gain, high_gain.
"""
import argparse, glob, json, os, subprocess, sys, tempfile
from concurrent.futures import ThreadPoolExecutor
import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.abspath(os.path.join(HERE, "..", ".."))

ap = argparse.ArgumentParser()
ap.add_argument("label")
ap.add_argument("--corpus", default=os.path.join(tempfile.gettempdir(), "soundscout-corpus"))
ap.add_argument("--replay", default=None)
ap.add_argument("overrides", nargs="*")
args = ap.parse_args()


def cargo_target_dir():
    """Ask Cargo, so a target-dir set in .cargo/config.toml is honoured."""
    try:
        out = subprocess.run(
            ["cargo", "metadata", "--format-version", "1", "--no-deps"],
            cwd=os.path.join(REPO, "src-tauri"), capture_output=True, text=True, check=True,
        ).stdout
        return json.loads(out)["target_directory"]
    except (OSError, subprocess.CalledProcessError, ValueError, KeyError):
        return None


def find_replay():
    exe = "replay.exe" if os.name == "nt" else "replay"
    roots = [os.environ.get("CARGO_TARGET_DIR"), cargo_target_dir(),
             os.path.join(REPO, "src-tauri", "target")]
    for root in filter(None, roots):
        cand = os.path.join(root, "release", "examples", exe)
        if os.path.exists(cand):
            return cand
    sys.exit("replay tool not found: build it or pass --replay PATH")


replay_exe = args.replay or find_replay()
runs = os.path.join(args.corpus, "runs", args.label)
os.makedirs(runs, exist_ok=True)

# An onset is attributed to a transient that lands between 220 ms before and
# 60 ms after it; the analysis window and envelopes add latency.
BEFORE_MS, AFTER_MS = 220.0, 60.0


def ad(a, b):
    d = abs((a - b) % 360.0)
    return min(d, 360.0 - d)


def replay(meta):
    raw = os.path.join(args.corpus, meta["name"] + ".f32")
    out = os.path.join(runs, meta["name"] + ".jsonl")
    subprocess.run([replay_exe, raw, "48000", "2", out, *args.overrides],
                   capture_output=True, check=True)
    return meta, out


def score(meta, path):
    onsets, onset_angle, spreads, marks, jit = [], {}, [], [], []
    green = total = 0
    last_angle = {}
    for line in open(path, encoding="utf-8"):
        try:
            fr = json.loads(line)
        except json.JSONDecodeError:
            continue
        ps = [p for p in fr["pulses"] if isinstance(p.get("angle"), (int, float))]
        total += len(ps)
        green += sum(1 for p in ps if p.get("subtle"))
        if ps:
            marks.append(len({round(p["angle"], 2) for p in ps}))
        angs = [p["angle"] for p in ps]
        if len(angs) >= 2:
            spreads.append(max(ad(a, b) for i, a in enumerate(angs) for b in angs[i + 1:]))
        for p in ps:
            if p["id"] in last_angle:
                jit.append(ad(p["angle"], last_angle[p["id"]]))
            last_angle[p["id"]] = p["angle"]
        on = [p for p in ps if p.get("onset") and not p.get("subtle")]
        if on:
            onsets.append(fr["t"])
            onset_angle[fr["t"]] = max(on, key=lambda p: p["strength"])["angle"]

    # One physical event can fire several bands at once: collapse bursts.
    merged = []
    for t in onsets:
        if not merged or t - merged[-1] > 80:
            merged.append(t)

    ev = meta["events"]
    et = np.array([e["t"] for e in ev]) if ev else np.zeros(0)

    def hits_for(times):
        hit = np.zeros(len(ev), bool)
        for t in merged:
            c = np.where((times >= t - BEFORE_MS) & (times <= t + AFTER_MS))[0]
            if len(c):
                hit[c[np.argmin(np.abs(times[c] - t))]] = True
        return hit

    hit = np.zeros(len(ev), bool)
    spurious, errors = 0, []
    for t in merged:
        c = np.where((et >= t - BEFORE_MS) & (et <= t + AFTER_MS))[0]
        if not len(c):
            spurious += 1
            continue
        k = c[np.argmin(np.abs(et[c] - t))]
        hit[k] = True
        ref = ev[k].get("pan_deg")
        if ref is not None and t in onset_angle:
            errors.append(ad(onset_angle[t], ref))

    dur = meta["seconds"] * 1000.0
    chance = float(np.mean([hits_for((et + s) % dur).mean() if len(ev) else 0.0
                            for s in (3370.0, 7910.0, 12430.0)]))
    faint = np.array([e["rel"] <= -20 for e in ev], bool)
    far = np.array([e["hf_lf"] < 0.1 for e in ev], bool)
    return dict(seconds=meta["seconds"], n=len(ev), hit=int(hit.sum()), chance=chance * len(ev),
                faint_n=int(faint.sum()), faint_hit=int((hit & faint).sum()),
                far_n=int(far.sum()), far_hit=int((hit & far).sum()),
                onsets=len(merged), spurious=spurious, spreads=spreads, marks=marks,
                green=green, total=total, jitter=jit, errors=errors)


metas = [json.load(open(p)) for p in sorted(glob.glob(os.path.join(args.corpus, "clip*.json")))]
if not metas:
    sys.exit(f"no corpus in {args.corpus}: run build_corpus.py first")
with ThreadPoolExecutor(max_workers=8) as pool:
    results = [score(m, o) for m, o in pool.map(replay, metas)]

mins = sum(r["seconds"] for r in results) / 60
tot = lambda k: sum(r[k] for r in results)
cat = lambda k, empty: (np.concatenate([r[k] for r in results if r[k]])
                        if any(r[k] for r in results) else np.array([empty]))
spreads, marks, jitter, errors = cat("spreads", 0.0), cat("marks", 0.0), cat("jitter", 0.0), cat("errors", 180.0)

summary = dict(
    label=args.label, overrides=args.overrides, minutes=round(mins, 1),
    onsets_per_min=round(tot("onsets") / mins, 1),
    precision=round(1 - tot("spurious") / max(1, tot("onsets")), 3),
    recall=round(tot("hit") / max(1, tot("n")), 3),
    chance_recall=round(tot("chance") / max(1, tot("n")), 3),
    lift=round((tot("hit") - tot("chance")) / max(1, tot("n")), 3),
    faint_recall=round(tot("faint_hit") / max(1, tot("faint_n")), 3),
    far_recall=round(tot("far_hit") / max(1, tot("far_n")), 3),
    bearing_err_p50=round(float(np.percentile(errors, 50)), 1),
    within_7_5deg=round(float((errors <= 7.5).mean()), 3),
    within_15deg=round(float((errors <= 15).mean()), 3),
    marks_mean=round(float(marks.mean()), 2),
    spread_p50=round(float(np.percentile(spreads, 50)), 1),
    jitter_p90=round(float(np.percentile(jitter, 90)), 2),
    green_share=round(tot("green") / max(1, tot("total")), 3),
    reference_transients=tot("n"), scored_bearings=int(len(errors)),
)
print(json.dumps(summary, indent=2))
with open(os.path.join(args.corpus, "results.jsonl"), "a") as f:
    f.write(json.dumps(summary) + "\n")
