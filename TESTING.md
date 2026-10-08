# SoundScout closed alpha — tester guide

Thanks for testing. SoundScout is a visual sound radar for deaf and
hard-of-hearing players: it shows where sounds in your game are coming from.
This is an early build. Your reports decide what gets fixed and tuned next.

## Install

1. You need Windows 10 or 11 (64-bit). The WebView2 runtime is required; it
   ships with Windows 11 and with current Windows 10 updates.
2. Unzip anywhere and run `SoundScout.exe`. There is no installer.
3. The alpha build is not code-signed, so Windows may show *"Windows protected
   your PC"*. Choose **More info → Run anyway**.

To remove it: turn off *Start with Windows* in Settings if you enabled it,
delete the folder, and delete `%APPDATA%\com.soundscout.accessibility`.

## First run

- Drag the radar where you want it. Click **⚙** for Settings.
- Check the **status card** at the top of Settings. It should say *Receiving
  audio* and show your channel layout (stereo, 5.1, 7.1).
- Run the game in **borderless windowed** mode. The radar cannot draw over
  exclusive fullscreen.
- Use **5.1 or 7.1** output if your headset or sound card supports it (Windows
  Sound settings → your device → speaker configuration). Stereo cannot tell
  front from back, so the rear half of the radar is shaded.
- `Ctrl+Alt+S` turns click-through on and off, so your mouse goes to the game.
  A badge stays on screen while it is on.
- `Ctrl+Alt+1` / `2` / `3` load saved presets mid-game.

The README explains every mark on the radar.

## What we most want to know

In priority order:

1. **Footsteps.** Do nearby footsteps show up, and does the mark point at the
   player making them?
2. **Suppressed shots.** Are they detected, and in the right direction?
3. **Distant shots.** Do far-away shots show up, and in the right direction?
4. **False alarms.** Does the radar light up when nothing directional is
   happening: menus, quiet scenes, wind, rain, engines?
5. **Voice chat and music.** These should light the glow at the centre, not
   paint wedges.
6. **Anything confusing**: unclear marks, settings you couldn't find, text
   you couldn't read.

## How to report

For each report, include:

- The **version**, shown at the bottom of Settings (e.g. `v0.2.0-alpha.1`).
- The **game**, and the **channel layout** from the status card.
- **What happened vs. what you expected**, with rough time and place: "around
  12 minutes in, footsteps behind-left showed as front-right".
- Any settings you changed from the defaults.

Attach files from the **Data folder** (Settings → status card → *Data folder*):

- **Session log.** Press **Record session** before you play and press it again
  afterwards. Send the newest `session-….jsonl` file. It holds only what the
  radar detected: timings, angles, strengths and input level. It contains
  **no audio** and no game data.
- **`crash.log`**, if one exists. It is written only if the app hits an
  internal error.

Send reports to whoever invited you to the alpha, or open an issue at
<https://github.com/plaxerx/SoundRadar/issues>.

## Known limitations

- **Stereo has no front/back.** In stereo, sounds can only be placed across
  the front half.
- **Surround has not been tuned on real recordings yet.** 5.1 and 7.1 reports
  are especially valuable.
- **A sound dead ahead looks like centred music in stereo.** It may show as the
  centre glow rather than a wedge.
- **Direction is an estimate.** Median error on recorded PUBG gameplay is
  about 10°. Roughly 40% of marks land within ±7.5° and about 60% within ±15°.
- **Distance is a rough guess** from how much high-frequency sound survives.

## Fair play

SoundScout only listens to the audio Windows is already playing. It never
touches the game, its memory, its files, its network traffic, or anti-cheat.
Even so, each game's terms of service apply. Read `COMPLIANCE.md` before using
it in online matches. Use in online games is at your own risk.
