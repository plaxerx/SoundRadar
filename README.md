# SoundScout

Sound direction for deaf and hard-of-hearing players, drawn as light around
the edges of your monitor. A sound behind-left lights the lower left; a shot
straight ahead lights the top centre. Its colour tells you what kind of sound
it was (footsteps, gunfire, a sniper rifle, an explosion, a vehicle).

It is a standalone Windows app. No extra hardware, no game mod.

**Status: alpha (`0.3.0-alpha.1`), a full rebuild.** The 0.2 radar window is
gone; see [What changed in 0.3](#what-changed-in-03).

## How it works

1. **The game outputs to a 7.1 device that SoundScout monitors.** The best
   setup sends only the game to a virtual 7.1 audio device (for example the free
   VB-Audio Virtual Cable set to 7.1). Because the endpoint is 7.1, the game
   renders true discrete surround channels whatever headset you own.
2. **SoundScout listens to that device** with WASAPI loopback (the API OBS
   uses) and **passes the audio on to your headset**, downmixed to stereo.
   Voice chat and music stay on the headset and never reach the analysis.
3. **Direction.** Game engines place a sound by panning it between two
   neighbouring speakers. SoundScout measures the new energy in each channel
   and inverts that panning, so a sound panned between front-right and
   side-right lands at the right angle (within about a degree on test signals).
   Two sounds at the same moment from different directions stay separate.
4. **Type.** Each sound is classified by the active game profile: first against
   weapon signatures you learn from the game itself, then by ordered rules on
   its spectrum and envelope. The category sets the colour.
5. **The border.** Four thin, click-through, always-on-top strips sit on the
   edges of the chosen monitor. Ahead is the top centre, sides are mid-height,
   behind is the bottom centre, and 45° lands in a corner.

It **never** injects into, reads, or attaches to a game process, reads game
memory or game files, hooks DirectX, inspects network traffic, or touches
anti-cheat. Read [`COMPLIANCE.md`](COMPLIANCE.md) before using it online.

## Setup (PUBG)

1. Install a virtual audio cable such as VB-Audio Virtual Cable.
2. `mmsys.cpl` → **Playback** → **CABLE Input** → **Configure** → **7.1
   Surround**. Under **Properties → Advanced**, pick 48000 Hz.
3. Windows Settings → System → Sound → **Volume mixer** → PUBG → Output device:
   **CABLE Input**. Leave everything else on your headset.
4. In SoundScout → **Audio setup**: Monitored device = CABLE Input, turn on
   **passthrough**, pick your headset.
5. Press **Run channel test**: each speaker should light its own spot on the
   border, and you should hear the bursts in your headset.
6. Run PUBG in **borderless windowed** mode. Nothing can draw over exclusive
   fullscreen without hooking the game.
7. Optional: **Learn weapons** captures weapon signatures in Training Mode.
   Measured on 100 labelled PUBG weapon clips, weapon *classes* could not be
   told apart by their spectrum (chance level), so treat weapon colours as
   experimental. Gunfire itself is detected reliably (about 90% of shots).

A device that is already 5.1/7.1 (surround speakers, a USB headset in 7.1
mode) can be monitored directly with passthrough off.

## Reading the border (PUBG profile)

| Colour | Sound |
| --- | --- |
| Cyan | Footsteps |
| Red | Gunfire not matched to a learned weapon |
| Orange / amber / magenta / light yellow / lime / pink | Assault rifle / DMR / sniper / SMG / shotgun / pistol (needs learned signatures; experimental, see setup step 7) |
| White, dim | Bullet crack: the bullet's path passing you, **not** the shooter |
| Violet | Explosion |
| Green, soft and continuous | Sustained sound such as a vehicle |
| Slate | Anything else |

All colours, brightness, priorities and the rules themselves are editable on
**Sounds & colours**.

## Settings

- **Audio setup:** monitored device, passthrough device / volume / buffer,
  live per-channel meters, channel test, start with Windows.
- **Border:** monitor, which edges, bar thickness, opacity, bar length and
  end fade (in pixels along the edge), idle outline, hold, fade,
  show at most N sounds, sustained layer. Live preview and test pattern.
- **Detection:** sensitivity, hide my own sounds, classification window,
  audio recording for tuning.
- **Sounds & colours:** profile, per-type colour / brightness / priority /
  hold, rule editor, signature threshold.
- **Learn weapons:** capture and manage weapon signatures.
- **Sound log:** every classified sound with the features rules use.

The settings window is an ordinary window: put it on another monitor, and it
reopens where you left it. Closing it keeps the border running in the tray.

Hotkeys: `Ctrl+Alt+O` border on/off, `Ctrl+Alt+S` show/hide settings,
`Ctrl+Alt+T` test pattern.

Data lives in `%APPDATA%\com.soundscout.accessibility`: `config.json`,
`settings-window.json`, `profiles\<id>.json`, `recordings\`, and `crash.log`
if the app ever hits an internal error.

## Honest limits

- **Classification rules are a first pass.** They were checked on synthetic
  test signals, not yet on recorded 7.1 PUBG audio. Expect to tune them from
  the Sound log; weapon classes need learned signatures.
- **Signatures depend on distance.** Air dulls far shots; learn a far version
  of a weapon too.
- **Stereo has no front/back.** On a stereo device sounds behind you show in
  front.
- **Passthrough adds roughly 20–40 ms** of audio delay.
- The bottom edge sits over the taskbar on the desktop; in a borderless game
  the taskbar is hidden.

## Build from source

Prerequisites: Windows, Rust (MSVC), Node.js LTS, Visual Studio Build Tools
with the C++ workload.

```bash
npm install
npm run tauri dev
```

```bash
npm run tauri build -- --no-bundle
```

If the repository is in OneDrive, keep Cargo's target directory outside it
(see `HANDOFF.md`).

### Tuning offline

**Detection → Record audio** writes exactly what SoundScout hears, every
channel, to a WAV. Replay it through the same engine:

```bash
cd src-tauri
cargo run --release --example replay -- capture.wav src/profile/pubg.json
```

It prints every sound with its direction, category and features, then a
per-category summary.

## What changed in 0.3

- Circular radar window → full-monitor **edge border**.
- Stereo-histogram analyzer → **discrete-channel direction** from a 7.1
  source, with simultaneous-sound separation.
- Frequency-band colours → **game-profile sound types**, with learnable weapon
  signatures. First profile: PUBG. A generic profile is included.
- New persistent settings window, tray icon, passthrough, channel test,
  recording and replay of multichannel audio.
