# SoundScout

An accessibility tool for deaf and hard-of-hearing gamers. SoundScout listens
to the **Windows audio output** (the same mix your speakers receive) and turns
directional sound energy into a visual radar.

It works with any game or application that outputs stereo or surround sound.

## What it does — and deliberately does not do

SoundScout is an audio oscilloscope with directional awareness. It:

- Captures system audio via **WASAPI loopback**, the official Windows API also
  used by screen recorders such as OBS.
- Runs an FFT ~60×/second (window length scales with your device's sample
  rate), splits energy into low / mid / high bands with guard gaps, and
  estimates direction per frequency bin using an angular histogram with
  per-direction adaptive noise floors — so a loud sound in one direction
  cannot drown out a faint sound in another.
- Direction votes are weighted by onset flux and L/R coherence (the human
  "precedence effect"): transients localize, reverb tails don't.
- Two display modes: directional wedges (1°–30°), or falling circles that
  drop from rim to center on distinct sounds (opacity = intensity). A green
  layer marks sustained faint directional sound (ambience-adjacent), and
  non-positional audio (voice chat, centered music) is routed per frequency
  into the center dot — so a panned footstep still shows through music.
- Shows a **NO AUDIO / NO CAPTURE** warning when the capture goes silent or
  stops arriving, so a blank radar can be told apart from a broken capture.

It **never**:

- injects into any game process
- reads process memory or game files
- hooks DirectX or inspects network traffic
- recognizes any specific game's sounds, or identifies players/enemies
- interacts with anti-cheat software in any way

### Fair-play note

Even though SoundScout only visualizes audio, individual games' terms of
service decide what third-party tools are acceptable. If you plan to use it
with an online game, consider contacting the publisher's support to request an
accessibility accommodation in writing, and prefer running the radar on a
second monitor rather than overlaid on the game.

## Tips for best results

- **Set Windows to 5.1 or 7.1 output** (Settings → Sound → your device →
  spatial/channel configuration). Two channels carry *no* front/back
  information, so on a stereo endpoint sounds can only be placed across the
  front 180° — the rear half of the radar is shaded and rear alerts are
  unavailable. This is a limit of stereo itself, not of the tool.
- Adjust **Sensitivity** until quiet ambience stays dark and distinct sounds
  produce clear wedges. It lowers the detection threshold; it is not a volume
  control, so it works the same at any Windows volume.
- **Ctrl+Alt+S** toggles click-through. **Ctrl+Alt+1/2/3** load tuning presets.
- The status card at the top of Settings shows capture level, channel layout
  and sample rate — check it first if the radar looks wrong.

## Tuning with real gameplay

Turn on **Session logging** (Settings → Advanced), play, then:

```bash
node tools/analyze-session.mjs "%APPDATA%\com.soundscout.accessibility\session-<stamp>.jsonl"
```

It prints per-band pulse/onset counts, average strength and confidence, and a
direction rose, so tuning decisions come from recorded gameplay rather than
guesswork.

## Colors

| Band | Frequency | Default color | Typical sounds |
| ---- | --------- | ------------- | -------------- |
| Low  | 40–160 Hz | Orange | drums/explosions, vehicles, rumble |
| Mid  | 250–1400 Hz | Yellow | voices, melodic body, footstep body |
| High | 2.8–8 kHz | Blue | cymbals, gunshot cracks, glass, reloads |
| Green | any | Green | sustained faint directional (ambience-adjacent) |

Bands have deliberate guard gaps, and a band only claims a direction when no
other band has an overwhelmingly stronger co-located source (anti-spill).

A color-blind-friendly palette (Okabe–Ito) is available in Settings, along
with high-contrast mode, UI scaling, opacity, and light/dark themes.

## Building

Prerequisites: Rust (MSVC toolchain), Node.js LTS, VS 2022 Build Tools (C++).

```powershell
npm install
npm run tauri dev      # development
npm run tauri build --no-bundle   # release exe -> src-tauri/target/release/soundscout.exe
```

## Architecture

```
Windows Audio → WASAPI Loopback (cpal) → ring buffer
             → FFT (rustfft, Hann, size scaled to sample rate)
             → per-bin direction + precedence-effect vote weights
             → angular histogram (36 buckets, per-bucket noise floors)
             → tracking, spill veto → Tauri event (60 Hz)
             → React + Canvas radar renderer
```

- `src-tauri/src/audio/` — loopback capture, device handling
- `src-tauri/src/analyzer/` — FFT, adaptive floors, direction estimation
- `src-tauri/src/settings/` — persisted settings, tuning presets, autostart
- `src/radar/` — canvas radar renderer
- `src/settings/` — settings panel UI
- `tools/` — session-log analysis

Detection thresholds are expressed in **dB relative to an adaptive noise
floor**, so any control that changes how much shows up must move the gate, not
scale the input — see `HANDOFF.md` before adding one.
