# SoundScout closed alpha — tester guide

Thanks for testing. SoundScout lights the edges of your screen in the direction of game sounds,
coloured by the kind of sound, for deaf and hard-of-hearing players.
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

- Follow **Audio setup** in the settings window (also in the README): route
  the game to a virtual 7.1 device, monitor it, pass it through to your
  headset, then press **Run channel test**. Each speaker should light its own
  spot on the border.
- Run the game in **borderless windowed** mode.
- `Ctrl+Alt+O` toggles the border, `Ctrl+Alt+S` the settings window,
  `Ctrl+Alt+T` shows a test pattern.
- For weapon colours, use **Learn weapons** in PUBG's Training Mode.

## What we most want to know

In priority order:

1. **Footsteps.** Do nearby footsteps show up, and does the mark point at the
   player making them?
2. **Suppressed shots.** Are they detected, and in the right direction?
3. **Distant shots.** Do far-away shots show up, and in the right direction?
4. **False alarms.** Does the border light up when nothing directional is
   happening: menus, quiet scenes, wind, rain, engines?
5. **Colours.** Was a sound given the wrong type? Note the time; the Sound
   log shows why.
6. **Anything confusing**: unclear marks, settings you couldn't find, text
   you couldn't read.

## How to report

For each report, include:

- The **version**, shown at the bottom of Settings (e.g. `v0.3.0-alpha.1`).
- The **game**, and the **channel layout** from Audio setup → Status.
- **What happened vs. what you expected**, with rough time and place: "around
  12 minutes in, footsteps behind-left showed as front-right".
- Any settings you changed from the defaults.

Attach files from the data folder (Audio setup → *Open data folder*):

- **Audio recording** (optional, best for tuning). Settings → Detection →
  **Record audio**, play, **Stop**, and send the WAV from `recordings`. It
  contains the game audio SoundScout heard (and any voice that went to the
  same device), nothing else.
- Your profile file from `profiles\` if you changed colours, rules or learned
  signatures.
- **`crash.log`**, if one exists. It is written only if the app hits an
  internal error.

Send reports to whoever invited you to the alpha, or open an issue at
<https://github.com/plaxerx/SoundRadar/issues>.

## Known limitations

- **Rules are a first pass**, not yet tuned on real 7.1 PUBG audio.
- **Stereo has no front/back.**
- **Passthrough adds roughly 20–40 ms** of audio delay.
- **Exclusive fullscreen hides the border.** Use borderless windowed.
