# SoundScout

An accessibility tool for deaf and hard-of-hearing gamers. SoundScout listens
to the **Windows audio output** (the same mix your speakers receive) and turns
directional sound energy into a visual radar.

It works with any game or application that outputs stereo or surround sound.

## What it does — and deliberately does not do

SoundScout is an audio oscilloscope with directional awareness. It:

- Captures system audio via **WASAPI loopback**, the official Windows API also
  used by screen recorders such as OBS.
- Runs an FFT ~60×/second, splits energy into low / mid / high bands with
  guard gaps, and estimates direction per frequency bin using an angular
  histogram with per-direction adaptive noise floors — so a loud sound in one
  direction cannot drown out a faint sound in another.
- Direction votes are weighted by onset flux and L/R coherence (the human
  "precedence effect"): transients localize, reverb tails don't.
- Two display modes: thin directional wedges (≤5°), or falling circles that
  drop from rim to center on distinct sounds (opacity = intensity). A green
  layer marks sustained faint directional sound (ambience-adjacent), and
  mono/symmetric audio (voice chat, centered music) lights the center dot.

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
  spatial/channel configuration) if your game outputs surround. With surround
  channels SoundScout can distinguish front/back; with stereo it can only tell
  left/right.
- Adjust **Sensitivity** until quiet ambience stays dark and distinct sounds
  produce clear wedges.
- **Ctrl+Alt+S** toggles click-through mode from anywhere.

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
             → FFT (rustfft, 2048 pt, Hann) → band energies per channel
             → direction estimate + confidence → Tauri event (60 Hz)
             → React + Canvas radar renderer
```

- `src-tauri/src/audio/` — loopback capture, device handling
- `src-tauri/src/analyzer/` — FFT, adaptive noise floor, direction estimation
- `src-tauri/src/settings/` — persisted settings (JSON in app config dir)
- `src/radar/` — canvas radar renderer (wedges, onset rings)
- `src/settings/` — settings panel UI
