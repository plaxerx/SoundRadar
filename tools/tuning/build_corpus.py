"""Build a stereo evaluation corpus from recorded gameplay clips.

    python tools/tuning/build_corpus.py <clips_dir> [--out DIR] [--max 24]
        [--seconds 90] [--after 2026-06-23] [--track 1] [--max-width-db 16]

For each sampled clip this extracts one audio track as 48 kHz stereo float32
(`clipNN.f32`) and writes `clipNN.json` with reference transients found by an
onset detector that is deliberately independent of SoundScout's DSP. Clips whose
track is effectively mono (side channel more than --max-width-db below mid) are
skipped: they carry no directional information to score against.

Each reference transient records:
  t        time (ms)
  rise     dB above a rolling background
  rel      dB below the clip's loudest events (<= -20 counts as faint)
  hf_lf    2.6-9 kHz / 40-200 Hz energy ratio (< 0.1 counts as LF-only/distant)
  pan_deg  broadband left/right level pan * 90, only where the event clearly
           dominates its frame (rise >= 15 dB); null otherwise

Recording tools often store several audio tracks (e.g. mixed / game / mic).
--track selects the zero-based audio track; Outplayed stores game audio in 1.
Requires ffmpeg on PATH and numpy.
"""
import argparse, datetime, json, os, subprocess, sys, tempfile
import numpy as np

SR = 48000

ap = argparse.ArgumentParser()
ap.add_argument("clips_dir")
ap.add_argument("--out", default=os.path.join(tempfile.gettempdir(), "soundscout-corpus"))
ap.add_argument("--max", type=int, default=24)
ap.add_argument("--seconds", type=int, default=90)
ap.add_argument("--after", default=None, help="only clips modified on/after YYYY-MM-DD")
ap.add_argument("--track", type=int, default=1)
ap.add_argument("--max-width-db", type=float, default=16.0)
args = ap.parse_args()
os.makedirs(args.out, exist_ok=True)

clips = []
for d, _, fs in os.walk(args.clips_dir):
    for f in fs:
        if f.lower().endswith((".mp4", ".mkv", ".mov")):
            full = os.path.join(d, f)
            clips.append((os.path.getmtime(full), full))
clips.sort()
if args.after:
    cut = datetime.datetime.strptime(args.after, "%Y-%m-%d").timestamp()
    clips = [c for c in clips if c[0] >= cut]
paths = [p for _, p in clips]
if not paths:
    sys.exit("no clips found")
# Sample evenly across the whole range rather than one session's audio.
step = max(1, len(paths) // (args.max * 3))
candidates = paths[::step]


def extract(path, dst):
    cmd = ["ffmpeg", "-v", "error", "-y", "-t", str(args.seconds), "-i", path,
           "-map", f"0:a:{args.track}", "-ac", "2", "-ar", str(SR), "-f", "f32le", dst]
    return subprocess.run(cmd, capture_output=True).returncode == 0


def reference_transients(x):
    mono = x.mean(1)
    N, H = 1024, 240  # 5 ms hop
    win = np.hanning(N).astype(np.float32)
    frames = 1 + (len(mono) - N) // H
    idx = np.arange(N)[None, :] + H * np.arange(frames)[:, None]
    P = np.abs(np.fft.rfft(mono[idx] * win, axis=1)) ** 2
    f = np.fft.rfftfreq(N, 1 / SR)
    lo = P[:, (f >= 40) & (f < 200)].sum(1)
    hi = P[:, (f >= 2600) & (f < 9000)].sum(1)
    tot = P[:, (f >= 40) & (f < 9000)].sum(1) + 1e-20
    db = 10 * np.log10(tot)
    W = 200  # ~1 s rolling background
    bg = np.array([np.percentile(db[max(0, i - W):i + 1], 20) for i in range(len(db))])
    loud_ref = np.percentile(db, 99)
    ev, last = [], -999
    for i in range(2, len(db) - 4):
        if db[i] - bg[i] < 12 or db[i] < db[i - 1] + 3:
            continue
        if i - last < 24:  # 120 ms refractory: one event, not its decay
            continue
        pk = i + int(np.argmax(db[i:i + 4]))
        last = i
        ev.append({
            "t": pk * H / SR * 1000.0,
            "rise": float(db[pk] - bg[i]),
            "rel": float(db[pk] - loud_ref),
            "hf_lf": float(hi[pk] / (lo[pk] + 1e-20)),
        })
    return ev


def attach_bearings(x, events):
    N = 1024
    win = np.hanning(N).astype(np.float32)
    f = np.fft.rfftfreq(N, 1 / SR)
    band = (f >= 40) & (f < 9000)
    for e in events:
        c = int(e["t"] / 1000 * SR)
        s0 = max(0, c - N // 4)
        if s0 + N > len(x) or e["rise"] < 15:
            e["pan_deg"] = None
            continue
        L = (np.abs(np.fft.rfft(x[s0:s0 + N, 0] * win)) ** 2)[band].sum()
        R = (np.abs(np.fft.rfft(x[s0:s0 + N, 1] * win)) ** 2)[band].sum()
        e["pan_deg"] = float((R - L) / (R + L + 1e-20) * 90.0)


kept = 0
for path in candidates:
    if kept >= args.max:
        break
    name = f"clip{kept:02d}"
    raw = os.path.join(args.out, name + ".f32")
    if not extract(path, raw):
        continue
    x = np.fromfile(raw, dtype="<f4")
    if len(x) < SR * 2 * 20:
        os.remove(raw)
        continue
    x = x[: len(x) // 2 * 2].reshape(-1, 2)
    mid, side = 0.5 * (x[:, 0] + x[:, 1]), 0.5 * (x[:, 0] - x[:, 1])
    width = 10 * np.log10((mid ** 2).mean() + 1e-20) - 10 * np.log10((side ** 2).mean() + 1e-20)
    if width > args.max_width_db:
        os.remove(raw)
        continue
    events = reference_transients(x)
    attach_bearings(x, events)
    json.dump({"name": name, "width_db": float(width), "seconds": len(x) / SR,
               "events": events}, open(os.path.join(args.out, name + ".json"), "w"))
    kept += 1
    print(f"{name}  width {width:5.1f} dB  {len(x)/SR:5.1f}s  {len(events):4d} transients", flush=True)

print(f"kept {kept} stereo clips in {args.out}")
