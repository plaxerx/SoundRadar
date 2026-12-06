# SoundScout — Anti-Cheat Compliance Review

*Reviewed 2026-07-18, updated 2026-12-05 for the 0.3 rebuild, against publicly available PUBG (Krafton) and Valorant
(Riot Games) policies. This is a good-faith engineering review, not legal
advice.*

## What SoundScout technically is

- Captures one **audio output endpoint** via WASAPI loopback, the same
  official Windows API used by OBS. Since 0.3 the recommended endpoint is a
  third-party virtual 7.1 device that the player routes the game to with
  Windows' own per-app output setting; SoundScout then plays the audio on to
  the headset. It installs no driver of its own.
- Runs entirely in its own process. It does **not** inject code, open game
  process handles, read game memory, read or extract game files, hook
  DirectX/graphics, intercept network packets, simulate input, or automate any
  gameplay action.
- **Changed in 0.3:** game profiles categorise sounds (footsteps, gunfire,
  weapon class, explosion) and colour them. Categories come from rules on the
  sound's spectrum and envelope, and from weapon signatures the player records
  from the game's own audio (for example in PUBG's Training Mode). This is
  still a transformation of audio every player hears; hearing players identify
  weapons by ear the same way. It is, however, a step closer to the
  "displaying information" language below than 0.2's generic frequency bands,
  and should be weighed as such.
- Draws a light border on the edges of the screen in its own click-through
  windows. It does not alter the game's UI or rendering.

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
2. **The border is on-screen but outside the game.** It is comparable to
   the commercial light bars sold for the same purpose, which sit around the
   monitor. Players who want zero on-screen elements can put the border on a
   second monitor beside the game, at the cost of peripheral visibility.
3. **In-app disclaimer** (Settings panel): accessibility purpose, no intent
   to create competitive advantage, use with online games at your own risk,
   no liability for bans or suspensions.
4. **Ask for written accommodation**: users who depend on this tool should
   contact publisher support (Krafton / Riot player support) describing their
   hearing accessibility need and this tool's design, and keep the response.
5. **Honest uncertainty**: categories are estimates from audio alone; the
   tool never claims to know who made a sound, and it marks unmatched sounds
   as generic. No game files are read to build profiles.
6. **Where the rule thresholds come from**: the PUBG gunfire, explosion and
   bullet-crack thresholds were measured (2026-12-06) on publicly posted
   PUBG weapon recordings from the official PUBG wiki's audio category
   (pubg.fandom.com, Category:Audio), run through SoundScout's own analyzer
   offline. Only derived numbers (thresholds) are in the profile; no audio
   is shipped or stored in the repository, and the game installation is
   never read.

## Bottom line

| | Technical detection risk | Policy/ToS risk |
| --- | --- | --- |
| PUBG | Very low | Gray area — "helper" clause is broad |
| Valorant | Very low | Higher — strict "live advantage" stance; prefer built-in Sound Cues |

No third-party tool can *guarantee* compliance, because "unfair advantage" is
defined and enforced unilaterally by each publisher. SoundScout minimizes
every controllable risk and is offered strictly as an accessibility aid.
