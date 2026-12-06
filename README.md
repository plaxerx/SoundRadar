# SoundScout

**See where game sounds come from.** SoundScout lights the edges of your
screen in the direction of each sound, coloured by what it is: footsteps,
gunfire, explosions, vehicles. It's built for deaf and hard-of-hearing
players.

![A gunshot ahead-right lights the top edge, footsteps behind-left light the bottom-left corner, a vehicle on the right glows green on the right edge](docs/border-preview.png)

*Gunshot ahead-right lights the top edge. Footsteps behind-left light the
bottom-left. A vehicle to your right glows green on the right edge.*

- **Windows app, nothing to install in the game.** No mod, no extra hardware.
- **Reads the game's real surround channels** through a free virtual 7.1
  audio device, so direction includes front and back, whatever headset you
  own.
- **Never touches the game.** It only listens to the audio Windows plays,
  the same way OBS does. See [Is this a cheat?](#is-this-a-cheat)

**Status: alpha.** Tested so far with PUBG: Battlegrounds.

## Download

Get `SoundScout.exe` from the [latest release](https://github.com/plaxerx/SoundRadar/releases/latest).
Unzip it anywhere and run it; there's no installer.

The alpha isn't code-signed yet, so Windows may say *"Windows protected your
PC"*. Choose **More info → Run anyway**.

## Setup (about 5 minutes)

1. Install [VB-Audio Virtual Cable](https://vb-audio.com/Cable/) (free) and
   reboot.
2. Press `Win+R`, type `mmsys.cpl`. On **Playback**, select **CABLE Input**
   → **Configure** → **7.1 Surround**. Under **Properties → Advanced**, pick
   48000 Hz.
3. Start the game. In Windows Settings → System → Sound → **Volume mixer**,
   set the game's output to **CABLE Input**. Leave everything else (Discord,
   music) on your headset.
4. In SoundScout → **Audio setup**: monitored device = **CABLE Input**, turn
   on **passthrough**, pick your headset. The status should read
   **8 ch · Surround71**.
5. Press **Run channel test**. Each speaker should light its own spot on the
   border.

Run the game in **borderless windowed** mode; nothing can draw over
exclusive fullscreen without hooking the game. Use a wired headset if you
can: Bluetooth adds its own delay.

Already have a real 5.1/7.1 device (surround speakers, a USB headset in 7.1
mode)? Monitor it directly and leave passthrough off.

## Reading the border

| Colour | Sound |
| --- | --- |
| **Red** | Gunfire |
| **Cyan** | Footsteps |
| **Green**, steady | A sustained sound such as a vehicle engine |
| Violet | Explosion |
| White, dim | Bullet crack: the bullet passing you, **not** the shooter |
| Grey | Anything else |

Top edge = ahead, bottom edge = behind, sides = left and right, corners =
45°. Every colour, the bar size and opacity, and the rules themselves are
adjustable in Settings.

Hotkeys: `Ctrl+Alt+O` border on/off, `Ctrl+Alt+S` settings,
`Ctrl+Alt+T` test pattern.

## How accurate is it?

Measured, not guessed. The PUBG rules were tuned on 100 labelled weapon
recordings (about 2,750 shots) from the
[PUBG wiki](https://pubg.fandom.com/wiki/Category:Audio), run through
SoundScout's own analyzer.

| | Result |
| --- | --- |
| Real gunshots shown as gunfire | **90%** (suppressed and open alike) |
| Reloads, weapon draws, horns shown as gunfire | 3% |
| Echo tails lighting the green "vehicle" glow | 0.9% of the time (was 88%) |
| Direction on test signals | within about 1° |

**Not measured yet:** footsteps, explosions, engines and distant shots
(the wiki has no recordings of them). Telling weapon *types* apart (AR vs.
sniper) doesn't work from the sound alone; we measured it at chance level,
so all gunfire is red.

## Is this a cheat?

SoundScout never injects into or attaches to a game, reads game memory or
game files, hooks DirectX, inspects network traffic, or touches anti-cheat.
It shows only what the game already plays through your speakers, as light
instead of sound. That's the same thing commercial light bars for deaf
gamers do.

Publishers decide for themselves what counts as an unfair advantage. Read
[`COMPLIANCE.md`](COMPLIANCE.md) before using it online, and consider asking
the publisher's support for a written accessibility accommodation.

## Good to know

- **Passthrough adds a little audio delay** (roughly 30–60 ms). The border
  itself isn't delayed.
- **Stereo can't tell front from back.** If the status shows 2 ch, the
  virtual cable isn't set to 7.1 (setup step 2).
- **OLED monitors:** the bars show for about a second at a time in changing
  places, so burn-in risk is low. Keep **Idle outline** at 0 (the default):
  it's the one setting that draws something permanently.
- Your settings and profiles live in
  `%APPDATA%\com.soundscout.accessibility`. To uninstall, delete the app and
  that folder (and turn off *Start with Windows* first if you enabled it).

## Feedback

Testing it? [`TESTING.md`](TESTING.md) says what we most want to know and
how to report it. Open an issue here with what you saw, roughly when, and
the version from the bottom of Settings.

## For developers

Tauri 2 + Rust (WASAPI loopback via cpal, FFT analysis) and a React/TypeScript
settings window. Prerequisites: Windows, Rust (MSVC), Node.js LTS, Visual
Studio Build Tools with the C++ workload.

```bash
npm install
npm run tauri dev                     # run with hot reload
npm run tauri build -- --no-bundle    # release exe
cd src-tauri && cargo test --lib      # unit tests
```

Tuning tools, both running the same engine as the app:

```bash
# Replay a recording made with Settings → Detection → Record audio
cargo run --release --example replay -- capture.wav src/profile/pubg.json
# Score the rules on a folder of labelled clips (labels from file names)
cargo run --release --example corpus -- <wav folder> src/profile/pubg.json > sounds.jsonl
python tools/corpus_report.py sounds.jsonl
```

Architecture, signal chain, constants and test history are in
[`HANDOFF.md`](HANDOFF.md). If the repository sits in OneDrive, keep Cargo's
target directory outside it (see HANDOFF).

## License

[GPL-3.0](LICENSE).
