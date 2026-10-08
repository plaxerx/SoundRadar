# SoundScout — Engineering Notes

Working notes for anyone continuing development. The public overview is
`README.md`; the policy review is `COMPLIANCE.md`.

## Build

- Dev with hot reload: `npm run tauri dev`
- Release exe: `npm run tauri build -- --no-bundle`
- Replay tool: `cargo build --release --example replay` (in `src-tauri`)

The app must be closed before a release build or the linker fails with
`Access is denied (os error 5)` on the locked exe.

If the repo lives in OneDrive (or any sync folder), put Cargo's target dir
outside it — sync locking breaks build scripts and would sync gigabytes. Use a
local, untracked `src-tauri/.cargo/config.toml`:

```toml
[build]
target-dir = "C:/path/outside/the/sync/folder/soundscout"
```

Sync folders can also lock source files mid-write. A copy over a source file
has failed silently-looking with *Permission denied*; verify file contents after
scripted edits.

## Non-negotiable constraints

This is an accessibility tool, not a cheat. Never add: game process
interaction, memory reading, DirectX hooks, network inspection, game-specific
sound recognition or ML, anti-cheat interaction. Capture is WASAPI loopback of
the system mix only.

## Rule 1: move the gate, never scale the input

Every detection is `level − adaptive_floor − gate`. A constant multiplier on the
input is absorbed by the floor within about a second. The original sensitivity
and band-gain sliders scaled energy and had no lasting effect. Controls that
change how much shows up move the gate in dB:

- sensitivity → `gate_db = 18 − 16 · sensitivity`
- band weighting → `gate − 20·log10(gain) + BAND_GATE_TRIM[band]`

## Rule 2: measure on real stereo audio, not synthetic signals

A single-source synthetic burst once showed a 0° median bearing spread. On real
stereo gameplay the same build measured 129.6°. Mono or synthetic tests land all
energy in one direction bucket and hide exactly the failure modes that matter.
Use the tuning harness below.

## Code layout

- `src-tauri/src/analyzer/mod.rs` — all DSP. `Analyzer::process` is Tauri-free
  and is called both by the live loop (`run`) and by `examples/replay.rs`.
  `AudioFrame::log_line` is the single session-log format for both.
- `src-tauri/src/audio/mod.rs` — WASAPI loopback via cpal, reconnect logic.
- `src-tauri/src/settings/mod.rs` — settings, tuning presets, autostart.
- `src-tauri/src/lib.rs` — commands, hotkeys, window persistence.
- `src/hooks/useAudioFrames.ts` — frame state, contacts, capture status.
- `src/radar/Radar.tsx` — canvas renderer.
- `src/settings/` — settings panel and controls.
- `tools/analyze-session.mjs` — summarise one session log.
- `tools/tuning/` — corpus builder and scorer.

## Signal chain

1. **Capture.** Interleaved f32 ring buffer, ~170 ms. The capture loop reopens
   the stream when cpal reports an error, and in Auto mode when Windows' default
   output changes (checked every 2 s). Both used to require an app restart.
   WASAPI loopback delivers **no packets** while nothing plays, so the buffer
   counts samples written. After 200 ms without new samples the analyzer emits
   idle frames (silent level, no pulses) and leaves DSP state untouched.
   Re-analysing the frozen last window used to pin the meters at the last level,
   so NO AUDIO never appeared and the final sound lingered.
2. **Window.** ~60 analyses/s over the newest window. FFT size scales with sample
   rate (`fft_size_for`, ~43 ms): 2048 at 48 kHz, 4096 at 96 kHz.
3. **Per-bin direction**, computed once and shared: stereo `pan · 90`, or a
   surround speaker-vector sum with rear-bias warp.
4. **Vote weights.** Onset flux × L/R coherence (precedence effect), floor 0.15
   so steady content barely votes.
5. **Centre routing**, per bin: correlated, centred bins (voice chat, music) feed
   the centre glow instead of the histogram.
6. **Histogram.** 72 buckets of 5°, each with its own adaptive floor, so a loud
   sound in one direction cannot mask a faint one elsewhere. Two guards:
   - `BUCKET_FLOOR_MARGIN_DB`: no bucket floor may fall below an even share of
     the band's typical energy minus 6 dB. Unbounded, empty buckets collapsed to
     digital silence and the next sliver of energy read as a ~100 dB event.
   - `BUCKET_ENV_DECAY`: per-bucket peak-hold, instant attack.
7. **Ambient filter** subtracts the spatial mean; peak gate `0.06 + ambient·0.18`.
8. **Peaks.** Max `MAX_TRACKS` (2) per band, ≥30° apart. Sidelobe rejection
   drops a peak under half of a stronger one within 55°. Sorting uses
   `total_cmp`, since NaN would otherwise panic the thread.
9. **Tracking** (≤35° match). Piano-key envelope: instant attack, ×0.92/frame
   decay (sustained ×(0.97 + faint·0.015)).
10. **Onsets are decided by the band, not the track.** `BAND_ATTACK_DB` (6 dB
    over the band's recent level, above the gate) marks a real arrival. That
    arrival goes to the strongest direction observed that frame, subject to
    `ONSET_REFRACTORY` (~180 ms). The track then snaps its bearing to that frame's
    observation, not its smoothed history. The old per-track re-attack rule
    compared strength with a decaying display envelope. 71% of onsets were false
    re-attacks, and the onset stream matched real transients at chance level.
    The attack reference is primed from the first frame; starting it at digital
    silence put a phantom onset on screen whenever capture started.
11. **Self filter.** Within ±25° of front and strength > 0.75 → ×(1 − self·0.8).
12. **Cross-band spill veto** (another band within 20° at >2.2×; muted bands never
    veto), then **consensus** snaps pulses within 30° onto one bearing.
13. **Green layer** (`subtle`): age > 30 frames, strength 0.1–(0.3 + 0.3·faint),
    confidence > 0.35. Stricter than before; cut the green share from 39% to 17%
    and improved faint and distant recall.
14. **Distance estimate.** Per-bearing HF (2.6–9 kHz) vs LF (40–200 Hz) probes.
    Air absorbs highs with distance.
15. **Rear alert.** Faint onsets (0.05–0.45) within ±60° of rear, surround only.
16. **Session log.** `session-<ms>[-part].jsonl`, flushed every ~0.5 s, one stamp
    per recording shared by rollover parts. Seconds-resolution stamps used to
    let a quick off/on truncate the previous session.

## Tuning harness

```bash
# 1. Build an evaluation corpus from recorded clips (needs ffmpeg + numpy).
python tools/tuning/build_corpus.py "<clips folder>" --after 2026-06-23 --max 24
# 2. Build the replay tool, then score the current analyzer.
python tools/tuning/evaluate.py my-run
# 3. Parameter overrides without recompiling.
python tools/tuning/evaluate.py sens65 sensitivity=0.65
```

The corpus holds only clips with real stereo width. `build_corpus.py` records
reference transients with an onset detector independent of SoundScout's DSP. It
also records each transient's broadband stereo pan as a bearing reference.
`evaluate.py` reports precision, recall and lift above chance, faint and LF-only
recall, bearing error, and clutter.

**Lift is the recall number that matters.** Chance is the same onset stream
scored against time-shifted transients. A detector that fires constantly shows
high raw recall and ~zero lift.

### Result of the final tuning pass

Corpus: 24 stereo clips (20 min) of PUBG gameplay, 2,399 reference transients,
1,822 scored bearings. Same corpus and scorer before and after:

| Metric | Before | After |
| --- | --- | --- |
| Onsets per minute | 331.3 | 134.6 |
| Onsets matching a real transient | 48.1% | 75.2% |
| Recall above chance (lift) | 3.6% | 25.8% |
| Median bearing error | 45.3° | 9.9° |
| Bearings within ±7.5° | 11.4% | 40.6% |
| Bearings within ±15° | 22.1% | 63.0% |
| Distinct bearings per frame | 3.73 | 2.45 |
| Median spread of simultaneous marks | 129.6° | 69.1° |
| Track wobble p90 | 15.4°/frame | 9.7°/frame |

Raw faint and LF-only recall read lower after (89.6→84.7%, 88.1→75.5%). The
before figures ride on a detector firing at near-chance, so compare lift.

Measured variants that were **not** kept:

- Stereo edge stretch: within ±7.5° only +0.6 pts, and spread widened.
- Sensitivity 0.65–0.8: about +2 pts distant recall, but worse bearing error
  and precision. Default stays 0.5.

### What the data does not establish

- **Surround is not validated.** The recordings are stereo. The histogram-floor,
  onset and consensus changes are channel-agnostic, but the surround mapping
  itself has not been scored against real audio.
- **No footstep ground truth.** References are generic transients. Bearing
  accuracy is dominated by centred events (73%), largely the player's own
  gunfire.
- Earlier clips were effectively mono (side channel ~25 dB below mid) and are
  unusable for direction. Newer ones carry 2–15 dB of stereo width.
- Confidence does not predict bearing error on this data, so it is not
  displayed.

### Regression check for 0.2.0-alpha.1

The clip folder was resampled (24 clips, 24.4 min, 2,946 transients, partly
different clips). Median bearing error 9.8°, within ±7.5° 41.0%, within ±15°
60.6%, lift 26.2%, precision 73.1%, 135.4 onsets/min. That is in line with
the table above.

## Robustness

- The analyzer thread runs under `catch_unwind` (`audio::Engine::start`) and
  restarts after 1 s with fresh state. Release builds use `panic = unwind`;
  switching to `abort` would disable this.
- A panic hook (`install_crash_log` in `lib.rs`) appends each panic, with
  version and thread name, to `crash.log` in the config folder.
- `audio::lock` recovers poisoned mutexes so a panic in one thread cannot
  cascade into the audio callback.

## Persistence

- `settings.json` — full settings. BOM-tolerant reads; a hand edit in Notepad
  used to silently reset everything.
- `window.json` — position, saved on move (throttled) and close, validated
  against current monitors.
- `presets.json` — tuning-only presets with names.
- Start with Windows — per-user Run key via `reg.exe`.

## Open items

1. Valorant: borderless windowed was ruled out. Check the status card during a
   match. A live meter with a blank radar means filtering; a flat meter means
   capture gets nothing. Also confirm the output device wasn't switched (Auto
   now follows default-device changes).
2. Validate the surround path against real 5.1/7.1 recordings.
3. Per-app loopback exclusion (`PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE`)
   would replace heuristic centre routing with true voice-chat exclusion.
4. In stereo a dead-ahead game sound is indistinguishable from centred music.
5. "Premium" rear alert is a plain toggle; there is no licensing.
6. No installer (`bundle.active = false`), no code signing and no update path.
   The alpha ships as a zipped exe. An MSI bundle would need a numeric-only
   version, since WiX rejects `-alpha` pre-release tags.
