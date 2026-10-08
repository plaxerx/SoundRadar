# SoundRadar

A visual sound radar for deaf and hard-of-hearing players of first-person
shooters. It shows **where sounds are coming from**: footsteps, gunfire,
vehicles. Players who can't hear directional audio get the same cues that
hearing players get from their headphones.

The desktop app itself is named **SoundScout**. It is a standalone Windows
program, not a game plugin or mod.

**Status: closed alpha (`0.2.0-alpha.1`).** Testers: start with
[`TESTING.md`](TESTING.md).

## How it works — and what it never does

SoundScout listens to the **Windows audio output**: the same mix your speakers
or headset receive. It uses WASAPI loopback, the official Windows API that
screen recorders such as OBS use. It turns that audio into direction marks on a
small always-on-top radar.

It **never**:

- injects into, reads from, or attaches to any game process
- reads game memory or game files
- hooks DirectX or inspects network traffic
- recognises any specific game's sounds, or identifies players or enemies
- interacts with anti-cheat software

It is generic acoustics applied to whatever your PC is playing, so it works with
any game that outputs stereo or surround sound.

> **Fair play.** Even a tool that only visualises audio is subject to each
> game's terms of service. Read `COMPLIANCE.md` before using it in online play.
> Consider asking the publisher for a written accessibility accommodation. The
> in-app disclaimer applies: use with online games is at your own risk.

## Reading the radar

The radar is a first-person view, not a compass. The red chevron at the top is
**straight ahead**.

| Mark | Meaning |
| --- | --- |
| Orange wedge | Low frequencies, 40–200 Hz: explosions, vehicles, distant gunfire |
| Yellow wedge | Mid frequencies, 260–1400 Hz: voices, footstep body |
| Blue wedge | High frequencies, 2.6–9 kHz: cracks, reloads, close footsteps |
| Green wedge (translucent) | Sustained faint directional sound, ambience-adjacent |
| Glow at the centre | Non-positional audio such as voice chat or centred music |
| Contact dot + clock readout | A recent sharp sound held on screen, e.g. `10:30 · close · ×3` |
| Red ring from the centre | A **faint** new sound behind you (surround only) |
| `NO AUDIO` / `NO CAPTURE` | Nothing is reaching the app. Check the output device. |

**Contacts** matter most for footsteps. A footstep is over in well under a
second, so sharp sounds stay on the radar for a few seconds after they end.
Repeated hits on one bearing count up (`×3`); that usually means someone moving.
The readout points at the highest-priority contact. Quiet, repeating sources
rank above loud ones, because a nearby gunshot is already obvious.

**Distance** is an estimate, not a rangefinder. Air absorbs high frequencies
with distance, so sounds with strong highs are drawn nearer the centre, and
low-only rumbles sit out at the rim.

## Getting the best results

- **Use 5.1 or 7.1 output** if your hardware supports it (Windows Sound
  settings → your device → speaker configuration). Stereo carries **no
  front/back information at all**: sounds can only be placed across the front
  half. The radar shades the rear half and disables rear alerts in stereo. That
  is a limit of stereo, not of the tool.
- Run games in **borderless windowed** mode. Always-on-top windows cannot draw
  over exclusive fullscreen.
- Check the **status card** at the top of Settings first when something looks
  wrong. It shows capture level, channel layout and sample rate.
- The **Data folder** button opens `%APPDATA%\com.soundscout.accessibility`:
  settings, session logs, and `crash.log` if the app ever hits an internal
  error. The analyzer restarts itself after such an error.

### Controls

- `Ctrl+Alt+S` toggles click-through, so mouse input passes to the game. A badge
  stays on screen while it is on, so the way back is always visible.
- `Ctrl+Alt+1` / `2` / `3` loads tuning presets, even mid-game.
- Settings: sensitivity, ambient and self filters, per-band weighting, mark size
  (1–20°), contact hold, falling-circle display mode, colour-blind and custom
  palettes, high contrast, opacity, size and start-with-Windows.

## How accurate is it?

The final tuning pass was measured on **20 minutes of recorded stereo PUBG
gameplay** (24 clips, 2,399 transients). An independent onset detector on the
raw audio supplied the reference sounds. Each sound's broadband left/right pan
supplied its reference bearing. The replay tool fed the recordings through the
exact same DSP the app runs.

| | Before tuning | After tuning |
| --- | --- | --- |
| Median bearing error | 45.3° | **9.9°** |
| Bearings within ±7.5° (a 1/24-circle mark) | 11.4% | **40.6%** |
| Bearings within ±15° | 22.1% | **63.0%** |
| Detections per minute | 331 | **135** |
| Detections matching a real sound | 48% | **75%** |
| Detection above chance | 3.6% | **25.8%** |
| Distinct bearings shown at once | 3.7 | **2.5** |

What these numbers do **not** show:

- **Surround was not validated.** The recordings are stereo.
- **They are not footstep-specific.** The references are generic sharp sounds,
  and most scored events sit near the centre, largely the player's own gunfire.
- The reference bearing is a stereo-pan estimate, not ground-truth positions
  from the game.

## Build from source

Prerequisites: Windows, Rust (MSVC toolchain), Node.js LTS, and Visual Studio
Build Tools with the C++ workload.

```bash
npm install
npm run tauri dev
```

```bash
npm run tauri build -- --no-bundle
```

Close the app before a release build; Windows locks the running exe. If the
repository is inside OneDrive or another sync folder, point Cargo's target
directory outside it (see `HANDOFF.md`).

## Tuning with your own recordings

**Live session logs.** Press **Record session** in Settings, play, stop, then
summarise the log:

```bash
node tools/analyze-session.mjs "%APPDATA%\com.soundscout.accessibility\session-<stamp>.jsonl"
```

**Replay recorded clips offline.** This runs the app's DSP against video
recordings and scores it. It needs ffmpeg and Python with numpy.

```bash
cd src-tauri && cargo build --release --example replay
```

```bash
python tools/tuning/build_corpus.py "<folder of recorded clips>" --max 24
```

```bash
python tools/tuning/evaluate.py baseline
```

```bash
python tools/tuning/evaluate.py try-higher-sensitivity sensitivity=0.65
```

Compare **lift** (recall above chance), not raw recall. A detector that fires
constantly scores high raw recall and no lift.

## Architecture

```
Windows audio ─► WASAPI loopback (cpal) ─► ring buffer
  ─► FFT per channel (window scales with sample rate)
  ─► per-bin direction, weighted by onset flux × stereo coherence
  ─► 72-bucket direction histogram, one bounded noise floor per bucket
  ─► peaks ─► tracks ─► band-attack onsets ─► spill veto + bearing consensus
  ─► 60 Hz event ─► React + canvas radar
```

- `src-tauri/src/analyzer/` — all DSP. `Analyzer` is shared by the app and the
  replay tool.
- `src-tauri/src/audio/` — loopback capture and reconnection.
- `src-tauri/src/settings/` — settings, presets, autostart.
- `src-tauri/examples/replay.rs` — offline replay of recorded audio.
- `src/` — radar renderer, contacts, settings UI.
- `tools/` — session-log summary and tuning harness.

Engineering notes, including the measured reasoning behind each tuning
constant, are in `HANDOFF.md`.

## License

GPL-3.0 — see `LICENSE`.
