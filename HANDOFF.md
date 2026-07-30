# SoundScout — Engineering Handoff Notes

*Updated 2026-07-20 after the tuning/UI overhaul. Supersedes the original
build-phase notes.*

## Current state

Working release build: `C:\Users\mikke\.cargo-target\soundscout\release\soundscout.exe`
(target dir is outside the repo because OneDrive file locking breaks Cargo
builds — see `src-tauri/.cargo/config.toml`). Desktop shortcuts point at it.

Build: `npm run tauri build -- --no-bundle`. Dev (hot reload, preferred for UI
work): `npm run tauri dev`. The app must be stopped before a release build or
the exe is locked.

Git repo initialised. `3b14922` is the last commit of the pre-overhaul build —
roll back to it if a tuning change makes things worse.

## Non-negotiable constraints (accessibility tool, not a cheat)

Never add: game process interaction, memory reading, DirectX hooks, network
inspection, game-specific sound recognition/ML, anti-cheat interaction.
See COMPLIANCE.md for the PUBG/Valorant policy review and the in-app
disclaimer in the settings panel.

## The gain-vs-gate rule (read before touching any control)

Every detection is `level − adaptive_floor − gate`. **Any constant multiplier
applied to the input is absorbed by the floor within about a second and has no
lasting effect.** This silently broke both the sensitivity slider and the three
band-gain sliders in the original build: they scaled energy, the floors ate the
change, and the only visible effect was a ~1 s burst while floors re-adapted.

Controls that change *how much shows up* must therefore move the **gate in dB**:

- Sensitivity → `gate_db = 18 − 16 · sensitivity`
- Band weighting → `band_gate = gate_db − 20·log10(band_gain)`

Controls that operate on the already-normalised `excess` value (ambient filter,
self filter, faint boost) are unaffected by this rule.

## Signal chain (src-tauri/src/analyzer/mod.rs)

1. WASAPI loopback via cpal (`audio/mod.rs`): input stream on an output
   device = loopback. Interleaved f32 ring buffer, ~170 ms.
2. ~60 Hz analysis. **FFT size scales with sample rate** (`fft_size_for`,
   ~43 ms window): 2048 @ 48 kHz, 4096 @ 96 kHz. A fixed 2048 gave only *three*
   usable bins in the low band on a 96 kHz endpoint.
3. Capture RMS → `input_level` / `input_db`, emitted every frame so the UI can
   prove audio is arriving.
4. Per-bin direction: stereo pan formula, or surround speaker-vector sum
   (channel maps in `channel_angles`; rear-bias warp applied).
5. **Precedence-effect vote weights**: onset flux × L/R coherence. Sustained
   reverb tails vote weakly so transients dominate localisation.
6. **Per-bin centre routing** (replaces the old global `detect_comms`): a
   per-bin `center_score` from coherence + pan (stereo) or C-channel dominance
   (surround) pulls non-positional audio into the centre glow and out of the
   histogram. The old detector blanked *every band* when it tripped, so a
   centred music bed could hide a panned footstep completely.
7. Angular histogram: 36 × 10° buckets, **each with its own adaptive noise
   floor** (the anti-drown-out mechanism). `adapt_floor` drops fast (0.3),
   rises slowly (0.015), and catches up fast (0.25) when >30 dB behind — that
   last branch fixes the noisy first seconds after launch or a device change.
8. Ambient filter: subtract `ambient · spatial_mean · 1.6`; peak gate
   `0.06 + ambient·0.18`.
9. Peak picking (max 3/band, ≥30° apart) → track matching (≤35°).
   Sorting uses `total_cmp`, not `partial_cmp().unwrap()` — the latter panics
   on NaN and kills the analyzer thread silently.
10. Envelopes are piano-key: instant attack, ×0.92/frame decay (sustained green
    tracks ×(0.97 + faint·0.015)). Re-onset when a hit exceeds 1.6× the decayed
    envelope; this drives falling-circle re-triggers.
11. Self filter: within ±25° of front AND strength > 0.75 → ×(1 − self·0.8).
12. **Cross-band spill veto**: drop a pulse if another band has a source within
    20° at >2.2× strength. **Muted bands are excluded as veto sources** — muting
    a band must never hide sources in the bands you can still see. Green pulses
    are exempt (separate semantic layer).
13. Muted bands are dropped in Rust, so the renderer draws everything it gets
    and `overall` (centre-dot level) reflects only what is on screen.
14. Green channel (`subtle`): age > 20 frames, strength 0.05–(0.35+0.35·faint),
    confidence > 0.3. Rendered ≤75% opacity.
15. Rear alert: onset, strength 0.05–0.45 (faint only), rear ±60°, **and only
    when `surround` is true** — see the stereo limitation below.
16. Emits `audio-frame` at 60 Hz; optional JSONL session log with automatic
    rollover at 400k lines.

## The stereo limitation (structural, not a bug)

Two channels carry **no front/back information**. Stereo direction is
`pan · 90`, so sources can only ever be placed across the front 180°; the rear
half of the radar is unreachable, `rearBias` does nothing, and the rear alert
can never fire. The UI is honest about this: the rear half is shaded, the rear
controls are disabled with an explanation, and the status card says "stereo".

The user's Sound BlasterX AE-5 Plus exposes **both** a 2-channel and a
6-channel endpoint at 96 kHz. Which one Windows defaults to decides whether
rear detection works at all.

## Frontend (src/)

- `types.ts` — settings schema, defaults, `wedgeDegrees()` (1°–30°), and
  `paletteFor()`. Palettes carry `smart` and `alert` colours; the colour-blind
  palette moves the smart channel off green (green vs orange/yellow is the
  classic deuteranopia confusion) to Okabe–Ito reddish-purple.
- `hooks/useAudioFrames.ts` — mutable ref for 60 Hz rendering (no React
  re-renders), plus an `AudioStatus` mirrored into React at 5 Hz for the
  diagnostics card, with silence and stale-frame detection.
- `radar/Radar.tsx` — canvas rAF renderer. Wedges (1°–30°) or falling circles.
  Draws a **NO AUDIO / NO CAPTURE** warning when the capture is silent >3 s or
  frames stop arriving — a blank radar and a broken capture are otherwise
  indistinguishable, which is useless if you cannot hear.
- `settings/Controls.tsx` — `Slider` (with numeric entry), `Toggle`, `Section`.
- `settings/SettingsPanel.tsx` — status card + collapsible Detection / Display /
  Window / Presets / Advanced sections.
- Opacity applies to `.radar-layer` only, so the settings panel stays legible at
  low overlay opacity.
- Hotkeys (registered in `lib.rs`): Ctrl+Alt+S click-through,
  Ctrl+Alt+1/2/3 load presets.

## Persistence

- `settings.json` — full settings.
- `window.json` — position, saved throttled on move (1 s) *and* on close, so it
  survives a hard kill. Restore validates the point against current monitors
  and centres if it would land off-screen.
- `presets.json` — **tuning only** (`TuningPreset`), with names. Presets no
  longer carry window size, theme, opacity or click-through; loading one used to
  resize your window and could flip click-through mid-game.
- "Start with Windows" writes the per-user Run key via `reg.exe` (no extra
  dependency); the stored flag is reconciled with the registry at startup.

## Tooling

`node tools/analyze-session.mjs <session.jsonl> [--bucket 30]` summarises a
session log: duration, device, capture level, per-band pulse/onset/green
counts, a direction rose, and rear share. Logs live in
`%APPDATA%\com.soundscout.accessibility\` (Settings → Advanced → Open data
folder).

## Open items

1. **Valorant still not working** with borderless-windowed ruled out. Next step
   is empirical: run Valorant with the new build and read the status card. A
   live meter with a blank radar means our filters are suppressing it (try
   ambient/self filter at 0, comms filter off). A flat meter means the capture
   itself is getting nothing, which would be the first real evidence of
   Vanguard interference.
2. Per-app loopback exclusion (`ActivateAudioInterfaceAsync` with
   `PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE`) would replace the
   heuristic centre routing with true Discord exclusion. Unsafe WASAPI/COM.
3. In stereo, a dead-ahead game sound is genuinely indistinguishable from
   centred music; per-bin routing narrows this but cannot eliminate it.
4. "Premium" rear-alert is still a plain toggle — no licensing infrastructure.
5. No installer (`bundle.active = false`) and no update path.
6. Analyzer thread has no supervision; if it ever dies the UI now shows
   "NO CAPTURE" but does not restart it.
7. Tuning constants worth revisiting with real session data: spill ratio
   2.2/20°, re-onset ratio 1.6, decay 0.92, green age >20 frames, centre-routing
   smoothstep edges (0.88–0.985 coherence, 0.12–0.04 pan).

## Environment notes

- PowerShell sessions need a PATH refresh for cargo/node:
  `$env:Path = [Environment]::GetEnvironmentVariable("Path","Machine") + ";" + [Environment]::GetEnvironmentVariable("Path","User")`
- yt-dlp + ffmpeg installed (used for VOD spectrogram analysis).
