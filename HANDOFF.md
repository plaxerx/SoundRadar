# SoundScout — Engineering Handoff Notes

*Written 2026-07-20 at the close of the initial build/tuning phase. Intended
for the next session continuing bug fixing and refinement.*

## Current state

Working release build: `C:\Users\mikke\.cargo-target\soundscout\release\soundscout.exe`
(target dir is outside the repo because OneDrive file locking breaks Cargo
builds — see `src-tauri/.cargo/config.toml`).

Build: `npm run tauri build -- --no-bundle`. Dev: `npm run tauri dev`.
`cargo check` and `tsc` both clean as of this writing.

## Non-negotiable constraints (accessibility tool, not a cheat)

Never add: game process interaction, memory reading, DirectX hooks, network
inspection, game-specific sound recognition/ML, anti-cheat interaction.
See COMPLIANCE.md for the PUBG/Valorant policy review and the in-app
disclaimer in the settings panel. User intends eSports-caliber accessibility
for deaf/hard-of-hearing players.

## Signal chain (src-tauri/src/analyzer/mod.rs — everything lives here)

1. WASAPI loopback via cpal (`audio/mod.rs`): input stream on an output
   device = loopback. Interleaved f32 ring buffer, ~170 ms.
2. 60 Hz analysis: 2048-pt FFT, Hann, per channel.
3. **Sensitivity boost** = pure input energy gain `(1+9·s)²` (0% = unity,
   for users playing at low Windows volume). Detection gate is fixed 9 dB.
4. Per-bin direction: stereo pan formula, or surround speaker-vector sum
   (channel maps in `channel_angles`; rear-bias warp applied).
5. **Precedence-effect vote weights** (`vote_w`): onset flux × L/R coherence
   (coherence EMA k=0.25, stereo only). Sustained/reverb bins vote at ~7-25%.
6. Angular histogram: 36 × 10° buckets, **each with its own adaptive noise
   floor** (this is the anti-drown-out mechanism). Floor: fast down (0.3),
   slow up (k_up 0.015). Excess → gamma 0.7 compression.
7. **Ambient filter**: subtract `ambient · spatial_mean · 1.6` from all
   buckets; peak gate `0.06 + ambient·0.18`.
8. Peak picking (max 3/band, ≥30° apart) → track matching (≤35°).
9. **Envelopes are piano-key**: instant attack, ×0.92/frame decay
   (sustained green tracks: ×(0.97+faint·0.015)). Re-onset when a hit
   exceeds 1.6× the decayed envelope (drives falling-circle re-triggers).
10. **Self filter**: peaks within ±30° of front AND strength > 0.8 are
    attenuated ×(1−self·0.85) (own gunshots/steps signature).
11. **Cross-band spill veto**: drop a pulse if another band has a source
    within 20° at >2.2× strength (green exempt). Bands have guard gaps:
    low 40–160, mid 250–1400, high 2800–8000 Hz.
12. **Green channel** (`subtle`): track age >20 frames, strength
    0.05–(0.35+0.35·faint), confidence >0.3. Rendered ≤75% opacity, holds.
13. **Comms/center detection** (`detect_comms`): L/R correlation >0.85,
    |pan|<0.06, front pair dominant → center glow instead of wedges
    (catches Discord voice AND centered music/ambience).
14. Rear alert: onset, strength 0.05–0.45 (faint only), rear ±60°.
15. Emits `audio-frame` event 60 Hz; optional JSONL session log
    (`session-*.jsonl` in `%APPDATA%\com.soundscout.accessibility\`).

## Frontend (src/)

- `radar/Radar.tsx`: canvas rAF renderer. Wedges (≤5°, solid) or falling
  circles (700 ms drop, opacity = intensity). Green = SMART_COLOR #3dd68c.
  Chevrons (up = red, first-person view, not compass). Rear-alert red ring
  (~180 ms center→rim). Center glow (teal) for comms/music.
- `hooks/useAudioFrames.ts`: mutable ref state, no React re-renders at 60 Hz.
- Band mute chips (bottom hover), presets UI, help (`?`) panel.
- Hotkeys (registered in `lib.rs`): Ctrl+Alt+S click-through,
  Ctrl+Alt+1/2/3 load presets.
- Window position persisted to `window.json` (separate from settings so the
  frontend settings round-trip can't clobber it). Presets in `presets.json`.

## Calibration data gathered so far

- 20-min PUBG VOD (WackyJacky101) band analysis: ambience/rumble <200 Hz;
  voice harmonics 100–700 Hz; above ~1.5 kHz near-silent floor with sharp
  transients (footsteps/gunshots) — that drove the band boundaries.
- User's music reference for rhythm feel: Balatro theme (per-band tap
  expectations) and falling-key piano videos (instant attack, reverb fade).

## Known rough edges / next-session candidates

1. `overall` (center-dot breathing) is computed before the spill veto, so
   suppressed spill still inflates it slightly. Cosmetic.
2. Window restore doesn't sanity-check against current monitor layout — a
   disconnected monitor could restore the window off-screen.
3. Discord filter is a heuristic (mono-correlation). The robust fix is
   Windows process-loopback exclusion (ActivateAudioInterfaceAsync with
   PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE) — a chunk of unsafe
   WASAPI/COM code, deliberately deferred.
4. In stereo output, dead-ahead game sounds resemble centered music and can
   be absorbed by the comms filter (corr threshold 0.85). Surround output
   avoids this; it's the recommended setup.
5. "Premium" rear-alert is a plain toggle — no licensing/feature-gating
   infrastructure exists yet.
6. First ~2–3 s after launch/device-change are noisy while adaptive floors
   calibrate. Could pre-seed floors from a short warmup mute.
7. Session-log analysis workflow exists (user will play PUBG with logging on
   and provide JSONL for offline tuning) but no analysis tooling written yet.
8. Tuning constants worth revisiting with real data: spill ratio 2.2/20°,
   re-onset ratio 1.6, decay 0.92, green age >20 frames, comms corr 0.85.

## Environment notes

- PowerShell sessions need a PATH refresh for cargo/node:
  `$env:Path = [Environment]::GetEnvironmentVariable("Path","Machine") + ";" + [Environment]::GetEnvironmentVariable("Path","User")`
- yt-dlp + ffmpeg installed (used for VOD analysis).
- Not a git repository yet — consider `git init` + initial commit.
