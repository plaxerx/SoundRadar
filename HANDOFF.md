# SoundScout — Engineering Notes

Working notes for anyone continuing development. The public overview is
`README.md`; the policy review is `COMPLIANCE.md`.

## Build

- Dev with hot reload: `npm run tauri dev`
- Release exe: `npm run tauri build -- --no-bundle`
- Tests: `cargo test --lib` (in `src-tauri`)
- Replay: `cargo run --release --example replay -- capture.wav [profile.json] [key=value ...]`

Close the app before a release build or the linker fails on the locked exe.

Keep Cargo's target dir outside OneDrive with a local, untracked
`src-tauri/.cargo/config.toml`:

```toml
[build]
target-dir = "C:/path/outside/the/sync/folder/soundscout"
```

Prefer one release build over `tauri dev` for long manual tests: the dev
watcher relaunches the app on every source save.

## Constraints

Accessibility tool, not a cheat. Never add: game process interaction, memory
reading, DirectX hooks, network inspection, anti-cheat interaction, extraction
of game files. Capture is WASAPI loopback of an output endpoint only.

Game-specific *categorisation* is allowed since 0.3 (owner decision,
2026-12-05): profiles classify sounds from the audio the player hears, with
weapon signatures learned from that audio. See `COMPLIANCE.md`.

## Code layout

- `src-tauri/src/engine/mod.rs` — DSP. Tauri-free; shared by the live loop and
  `examples/replay.rs`.
- `src-tauri/src/engine/layout.rs` — speaker layouts by channel count;
  direction from channel amplitudes; multi-source split.
- `src-tauri/src/engine/classify.rs` — features, signatures, rules.
- `src-tauri/src/profile/` — profile model, built-ins (`pubg.json`,
  `generic.json`, embedded), user copies in `<config>/profiles`.
- `src-tauri/src/audio/mod.rs` — capture thread, analysis loop, scene
  emission, recording, learning, channel test.
- `src-tauri/src/audio/passthrough.rs` — drift-corrected resampling output and
  downmix.
- `src-tauri/src/overlay.rs` — edge windows, monitor list, Win32 styles.
- `src-tauri/src/settings/mod.rs` — `config.json`, window placement, autostart.
- `src-tauri/src/lib.rs` — commands, tray, hotkeys, crash log.
- `src/render/border.ts` — border renderer, shared by edge windows and preview.
- `src/overlay/Overlay.tsx` — one edge strip.
- `src/settings/` — settings window pages.

## Signal chain

1. **Capture.** cpal 0.18 loopback on the monitored endpoint → queue (1 s cap)
   → analysis thread; plus a passthrough ring (500 ms cap) when enabled.
   Reopens on stream error and, in default mode, when Windows' default output
   changes. Silence (no packets) is fed as zeros in real time, capped at 250 ms
   per step.
2. **Hop 10 ms, Hann window ~21 ms** (1024 @ 48 kHz) per channel, folded into
   24 log bands 80 Hz–16 kHz, scaled so a full-scale sine reads ~0 dB.
3. **Onset per band:** level summed over directional channels vs. a ~25 ms
   smoothed reference (`attack`) and vs. a slow floor (`gate`, rises 1.5 dB/s,
   falls fast). Sensitivity moves both thresholds (rule from 0.2: move the gate,
   never scale the input; the floor absorbs any gain).
4. **Direction per band** from the per-channel *rise* (new energy only).
   `Layout::directions` splits speaker peaks > 65° apart into separate sounds,
   so simultaneous sounds survive; peaks closer than that are one sound (FL+FR
   with a silent centre is straight ahead, which PUBG does). Within a group,
   amplitude vector sum inverts VBAP exactly for a two-speaker pan.
5. **Clustering** bands within 30°; clusters within 35° of an event started
   ≤ 3 hops ago merge into it.
6. **Tail suppression:** weak (< 14 dB attack), narrow (≤ 4 bands) onsets
   within 1 s of a louder sound from the same direction are dropped. Fixed the
   explosion tail re-triggering.
7. **Provisional class** from the first hop (decay conditions pass,
   signatures skipped), light shows at once; **final class** after
   `classifyMs` (default 60 ms) from direction-weighted channel spectra.
8. **Tracking:** hits within 22° and 1.5 s refresh one light; hold, then fade
   (per-category hold scale).
9. **Own-sound filter:** loud and centred/diffuse; hidden when `hideOwn > 0`.
10. **Sustained layer:** non-onset energy ≥ 6 dB over floor, direction from
    channel amplitudes, smoothed into 72 sectors.

Stereo is supported (VBAP at ±45° stretched to ±90°) but has no rear.

## Border renderer

Hard-bar style (owner request, 2026-12-05): a solid bar `depthPx` thick
(default 32) at `intensity` opacity (default 90%); each sound is a solid
segment `barLengthPx` long (default 75) centred on its direction, with a
steep quadratic fade of `barFadePx` (default 12) at each end. Faint sounds are
lifted (`sqrt(strength * 1.6)`) so they stay visible. Configs older than
`configVersion` 1 are moved to the new depth and opacity on load.

Each texel computes its angle from its monitor position (square-normalised ray
from the centre), maps it to a distance along the perimeter (`perimeterAt`),
and checks its distance to the nearest enabled edge. Per frame a perimeter LUT
(2 px bins) is built from the sources; texels look it up. Bar lengths are in
pixels along the perimeter, so a bar turns a corner unchanged. Four edge
windows therefore join seamlessly, and the preview uses the same code. Edge
windows: transparent, undecorated, topmost, `focusable(false)`,
`set_ignore_cursor_events(true)`, plus `WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE`.
Do **not** add `WS_EX_LAYERED` by hand: tao manages it with the
cursor-events call, and a bare layered style can stop WebView2 drawing.
Topmost is re-asserted every 3 s.

## Verified so far (2026-12-05)

- 9 unit tests: VBAP inversion, front-without-centre, stereo pans, diffuse
  flag, multi-source split, panned bursts located within 6°, simultaneous
  sounds separated, silence → nothing, built-in profiles reference valid
  categories and features.
- Synthetic 7.1 clip (6 gunshots around the circle, 6 footsteps at 135°, an
  explosion, a simultaneous gunshot + footstep): 15/15 sounds found, every
  angle within 1°, every category correct.
- Release build on the dev machine: settings window, test pattern on all four
  edges, ~40 MB, low CPU, clean quit.

## Not yet verified

- **Real PUBG 7.1 audio.** Rules are first-pass guesses; record a session and
  tune with replay.
- Passthrough over a long session (drift, dropouts) and the channel test on a
  real VB-Cable 7.1 setup.
- Multi-monitor placement with mixed DPI.
- Whether cpal 0.18's channel order matches each endpoint's channel mask in
  every configuration (5.1 "side" vs "back" both map to ±110°, which is fine).

## Next session: main-rig test (planned 2026-12-05 evening)

`SoundScout.exe` in the repo root is the release build of commit `6969098`
(branch `rebuild/edge-border`). It is untracked; do not commit it.

### Setup

1. Install VB-Audio Virtual Cable. `mmsys.cpl` → Playback → CABLE Input →
   Configure → **7.1 Surround**; Properties → Advanced → **48000 Hz**. Set
   CABLE Output (Recording tab) to 48000 Hz too, and the headset/speakers to
   48000 Hz. Turn off audio enhancements on CABLE Input.
2. Run `VBCABLE_ControlPanel.exe` as administrator; note the default Max
   Latency, then try lower (2048 samples or less).
3. Volume mixer → PUBG → Output: CABLE Input. Everything else stays on the
   headset. Use a **wired** headset (Bluetooth adds 100–200 ms by itself).
4. SoundScout → Audio setup: Monitored = CABLE Input, passthrough on → headset.
   Status card should read 8 ch · Surround71 · 48.0 kHz.
5. Run the **channel test**: 7 bursts clockwise from ahead (C, FR, SR, BR, BL,
   SL, FL), each lighting its own spot and audible in the headset.

### What to check and write down

- [ ] Channel test: each speaker lights the right place.
- [ ] Passthrough buffer: lowest value with no crackles / no "dropouts" in the
      status card. Start at 25 ms (default), try 15, 10, 8.
- [ ] Does the passthrough delay feel noticeable against gunshot muzzle flash?
- [ ] VB-Cable Max Latency used.
- [ ] Footsteps: lit in the right place? Coloured cyan?
- [ ] Gunfire: direction right? Own shots hidden (Hide my own sounds = 50%)?
- [ ] Bullet cracks vs. muzzle reports: separated? (crack = white, report = red)
- [ ] Vehicles: green sustained glow toward the vehicle?
- [ ] False alarms in quiet scenes, wind, rain, the plane.
- [ ] Learn weapons in Training Mode (set Hide my own sounds to 0 first):
      at least one AR, one DMR, one sniper; check they match afterwards.
- [ ] Border over the game in borderless windowed; any stutter or FPS change?
- [ ] CPU / memory of soundscout.exe after 30+ minutes.
- [ ] **Record audio** (Detection page) for 5–10 minutes of real play. This
      WAV is what the rules get tuned on with the replay tool.

Bring back: the WAV from `%APPDATA%\com.soundscout.accessibility\recordings`,
`profiles\pubg.json` (learned signatures), `crash.log` if present, and the
notes above.

## Passthrough latency

Audio Radar works the same way on PC: their USB-C Command Module only drives
the light bars; the audio goes game → their kernel-mode virtual 7.1 driver →
their app → headset. Their passthrough sits inside their own driver; ours is
VB-Cable plus the app's passthrough. They publish no latency figure.

Estimated budget for what the player *hears* (the border is not delayed by
passthrough; analysis reads the capture directly):

| Stage | Roughly |
| --- | --- |
| VB-Cable internal buffer | 5–20 ms (Max Latency setting) |
| Loopback capture period | ~10 ms (shared-mode engine period) |
| Passthrough ring target | 25 ms default (`passthroughBufferMs`, 5–120) |
| Output device | ~10–20 ms |
| **Total** | **~30–60 ms** (README's "20–40 ms" is optimistic; fix after measuring) |

Planned reductions, not yet built (decide after tonight's numbers):

1. Lower the default ring target and tighten the drift controller so ~5–10 ms
   holds without dropouts (`audio/passthrough.rs`: `target`, the 0.004
   correction gain, the `fill` smoothing).
2. Measure and show the actual passthrough delay in the status card (ring fill
   plus cpal callback timestamps).
3. IAudioClient3 low-latency shared mode (2.7–5 ms periods where the driver
   supports it) for capture and render. cpal cannot request it, so this means
   a small own WASAPI layer (the `windows` crate is already in the tree via
   tauri).
4. Own virtual 7.1 driver (Open item 2) removes the cable's buffer entirely.

## Main-rig test findings (2026-12-05)

- No rear direction: CABLE Input was still a 2-channel endpoint (registry
  device format 2 ch, mask 0x3, no speaker config), so PUBG rendered stereo.
  The Audio setup page already warns on 2 ch. Fix is configuring CABLE Input
  as 7.1 and restarting PUBG and SoundScout.
- Real gunshots were mostly logged as Other / Footsteps / Explosion (the
  owner confirmed most log rows were gunshots). Measured and fixed, see
  "Rules measured on labelled clips".
- The log repeated the same rows at t = 0.12 s: each capture reopen built a
  fresh engine that primed its floor from the stream's silent first frame,
  so ongoing ambience read as loud sounds everywhere. Fixed with a 0.3 s
  warm-up (floor = max seen), keeping the engine across same-format reopens,
  and retrying passthrough without reopening capture. Regression test
  `ambience_at_start_produces_nothing` fails on the old code. Reopens and
  their reasons now go to `audio.log` in the config folder.
- OneDrive left `src-tauri/gen/schemas/*.json` as online-only placeholders,
  which fails tauri-build with os error 362. They are generated and
  git-ignored: delete the folder and rebuild.

## Rules measured on labelled clips (2026-12-06)

Source: the 131 non-music files of the PUBG wiki's Category:Audio
(pubg.fandom.com), downloaded to `%USERPROFILE%\soundscout-data` (outside
the repo and OneDrive; never commit audio). They are stereo recordings of
in-game output, mostly at the shooter. Workflow:

```text
ffmpeg -i clip.ogg -c:a pcm_f32le -ar 48000 clip.wav      # per file
cargo run --release --example corpus -- <wav folder> src/profile/pubg.json > sounds.jsonl
python tools/corpus_report.py sounds.jsonl [--signatures sigs.json]
```

Labels come from file names (`LABELS` in the script). "Shots" are detected
sounds within 12 dB of each file's loudest.

| Measure | Before | After |
| --- | --- | --- |
| Gunshots called gunfire (2751 shots, 100 files) | ~23% | 90.2% |
| Reloads / draws / horns called gunfire (235 sounds) | 5.1% | 3.4% |
| Gunshots taken by the explosion rule | 18.9% | 0.2% |

- Gunfire is now `flatness >= 0.40 and lfRatio >= 0.10` (shots are broadband
  with real low end; reloads and horns are tonal or thin). Suppressed and
  open shots score the same (90.0% / 90.5%).
- Explosion moved above the gunshot range (`lfRatio >= 0.75, decayDb <= 3`).
  Not yet checked against real explosions: needs recordings.
- Weapon class from the spectral shape is at chance level (13% for six
  classes on the cleanest shots, chance 17%); signatures were not shipped.
  Suppressed vs open is separable (86.5%, chance 50%): a candidate category.
- Not covered by the clips: footsteps, explosions, engines, distant shots.
  The footsteps rule is still unmeasured (it fires on 32% of reloads).
- Sustained (green) layer lit 87.8% of weapon-clip time from echo tails
  and background. Two gates fixed it: a band that just had an onset feeds
  no sustained glow for 1.5 s (`ECHO_HOLD_SECONDS`), and a sector must stay
  on for 0.6 s (`SUSTAINED_PERSIST_SECONDS`) before it is drawn. Now 0.9%
  (94 of 100 clips show none; the rest are long full-auto bursts). Tests:
  `steady_hum_lights_sustained`, `shot_echo_does_not_light_sustained` (the
  latter fails with both gates off). Real engines are unmeasured.
- Bar ends were slanted: texels took their perimeter position along the
  ray to the screen centre, shearing the inner edge (~28 px at 32 px
  depth). Texels now project straight onto their nearest edge.

## Incidents

- 2026-12-05: every WASAPI stream on the dev machine failed (cpal 0.16:
  "configuration not supported"; raw `IAudioClient::Initialize`:
  `E_HANDLE`), and the machine later froze and needed a reboot. After the
  reboot, raw WASAPI and cpal 0.18 both work. The audio stack itself was
  wedged; no SoundScout code path was found that could cause that, but two
  hardening fixes went in: the silence feed is capped (an uncapped gap after a
  long stall could allocate minutes of zeros at once), and the manual
  `WS_EX_LAYERED` was removed. cpal was upgraded 0.16 → 0.18.

## Open items

1. Tune PUBG rules on recorded 7.1 gameplay; ship near/far default guidance.
2. Our own virtual 7.1 driver (no third-party cable). Needs WDK, an EV code
   signing certificate and Microsoft attestation signing; a large project.
   Also the end-state for passthrough latency (see Passthrough latency).
3. Per-edge weighting when an edge is disabled (rear sounds currently only
   spill onto the corners with the bottom edge off).
4. Installer, code signing, update path (`bundle.active = false`).

## Prior art note

Audio Radar (US 12,300,093 B2, "Visual feedback system and display
assembly") uses physical light bars around a display driven by a 7.1 source.
From the claim summary we could read, the claims centre on light sources in a
housing around the display panel. SoundScout draws only on-screen and uses no
light hardware. This is an engineering note, not a legal opinion; get the
claims reviewed by a patent attorney before distributing commercially.
