# SoundScout — Anti-Cheat Compliance Review

*Reviewed 2026-07-18 against publicly available PUBG (Krafton) and Valorant
(Riot Games) policies. This is a good-faith engineering review, not legal
advice.*

## What SoundScout technically is

- Captures the **system audio mix** via WASAPI loopback — the same official
  Windows API used by OBS and other screen/audio recorders.
- Runs entirely in its own process. It does **not** inject code, open game
  process handles, read game memory, modify game files, hook DirectX/graphics,
  intercept network packets, simulate input, or automate any gameplay action.
- Contains no game-specific logic: no PUBG/Valorant sound signatures, no ML
  classifiers, no enemy/player identification. It visualizes audio energy and
  direction generically, with explicit uncertainty (confidence wedges).
- Renders in a normal, visible desktop window owned by our process.

## PUBG (Krafton)

Sources:
- [Rules of Conduct](https://pubg.com/en/clause/rules_of_conduct)
- [Terms of Service](https://pubg.com/en/clause/term_of_service)
- [Dev Letter: Anti-Cheat Improvements](https://pubg.com/en/news/9001)

What the policy prohibits (paraphrased/quoted):

- "Unauthorized programs or hardware devices … that promote unfair game play"
  → permanent ban possible.
- ToS bans "any unauthorized third party programs or hardware devices that may
  affect the game or normal game play, including hacks, cheats, helpers,
  bots, scripts, trainers, automatic programs" and macro programs.
- Unauthorized changes to the game client, servers, or packet data.
- Krafton's anti-cheat guidance also penalizes "displaying information the
  game doesn't provide," altering the game UI, or "abnormally accessing the
  game client or its processes to collect data."

Assessment:

- SoundScout does **none** of the technically enumerated things: it never
  affects the game, its client, its processes, or its traffic. The linked Dev
  Letter concerns kernel-level cheat detection; SoundScout installs no driver
  and runs at normal user level, so there is nothing for the anti-cheat to
  detect beyond an ordinary desktop app.
- The exposure is the **"helpers" / unfair-advantage clause**, which is broad
  and interpreted solely by Krafton. A sound visualizer displays a
  *transformation of information the game itself provides to every player
  through audio* — it adds no hidden information — but Krafton has not
  publicly blessed sound visualizers, so this remains a **gray area by
  policy, not by mechanism**.
- Risk of *automated* detection/ban: very low. Risk of *policy* action (e.g.,
  after a report + manual review): cannot be ruled out.

## Valorant (Riot Games)

Sources:
- [Vanguard on-demand](https://www.riotgames.com/en/news/vanguard-on-demand)
- [Vanguard FAQ for Third-Party Applications](https://www.riotgames.com/en/DevRel/vanguard-faq)
- [Valorant Third-Party Applications policy](https://support-valorant.riotgames.com/hc/en-us/articles/38353516078227-Third-Party-Applications)

What Riot's policies say:

- Vanguard is kernel-level and blocks code injection, memory reading,
  vulnerable drivers, and DMA-style attacks. "External tools reading memory
  will no longer work." SoundScout reads no memory, so Vanguard's technical
  enforcement doesn't intersect with it.
- "There is absolutely no allow list for Vanguard" — Riot grants no
  per-application exemptions to anyone.
- Riot's third-party policy rejects tools that "create unfair live
  advantages" during a match (their published examples: hidden enemy info,
  recoil control, auto-callouts, live spike timers).
- Neither document addresses audio visualization or accessibility tools.

Assessment:

- Valorant is the **stricter** environment. Riot's "unfair live advantage
  during a match" language is exactly the clause a sound radar could be
  judged under, and Riot explicitly refuses allow-listing. Note that Valorant
  ships an official accessibility feature ("Sound Cues" / visual sound
  indicators), which reduces the practical need for SoundScout there — using
  the built-in feature is the fully safe option for Valorant.
- As with PUBG: automated detection of a loopback visualizer is very
  unlikely; policy judgment is Riot's alone.

## Comparison note

Some games treat visual sound indicators as a first-class accessibility
feature (Fortnite's "Visualize Sound Effects," Valorant's Sound Cues). This
supports the accessibility legitimacy of the concept, but each publisher
decides for its own game.

## Mitigations we implement or recommend

1. **No game interaction, ever** (enforced by design; see constraints in
   README). Nothing to detect, nothing that modifies gameplay.
2. **Second monitor / windowed placement recommended** rather than a
   click-through overlay on top of the game — visually indistinguishable
   from having a hardware audio meter on your desk.
3. **In-app disclaimer** (Settings panel): accessibility purpose, no intent
   to create competitive advantage, use with online games at your own risk,
   no liability for bans or suspensions.
4. **Ask for written accommodation**: users who depend on this tool should
   contact publisher support (Krafton / Riot player support) describing their
   hearing accessibility need and this tool's design, and keep the response.
5. **Honest uncertainty**: confidence wedges, no fake precision, no
   game-specific sound identification — the tool never claims to know what
   or who made a sound.

## Bottom line

| | Technical detection risk | Policy/ToS risk |
| --- | --- | --- |
| PUBG | Very low | Gray area — "helper" clause is broad |
| Valorant | Very low | Higher — strict "live advantage" stance; prefer built-in Sound Cues |

No third-party tool can *guarantee* compliance, because "unfair advantage" is
defined and enforced unilaterally by each publisher. SoundScout minimizes
every controllable risk and is offered strictly as an accessibility aid.
