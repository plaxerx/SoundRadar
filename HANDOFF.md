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

Each texel computes its angle from its monitor position (square-normalised ray
from the centre) and its distance to the nearest enabled edge. Per frame a
720-bin angle LUT is built from the sources; texels look it up. Four edge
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
