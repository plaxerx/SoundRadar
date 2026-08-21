#!/usr/bin/env node
// Summarise a SoundScout session log (JSONL) so in-game recordings can drive
// tuning decisions instead of guesswork.
//
//   node tools/analyze-session.mjs <path-to-session.jsonl> [--bucket 30]
//
// Logs live in %APPDATA%\com.soundscout.accessibility\ (Settings → Advanced →
// "Open data folder").

import { createReadStream } from "node:fs";
import { createInterface } from "node:readline";
import { argv, exit } from "node:process";

const args = argv.slice(2);
const file = args.find((a) => !a.startsWith("--"));
const bucketDeg = Number(args[args.indexOf("--bucket") + 1]) || 30;

if (!file) {
  console.error("usage: node tools/analyze-session.mjs <session.jsonl> [--bucket 30]");
  exit(1);
}

const BANDS = ["low", "mid", "high"];
const nBuckets = Math.round(360 / bucketDeg);

const stats = {
  frames: 0,
  pulses: 0,
  onsets: 0,
  subtle: 0,
  transient: 0,
  firstT: null,
  lastT: 0,
  rates: new Set(),
  channels: new Set(),
  inputDb: { min: Infinity, max: -Infinity, sum: 0, n: 0 },
  perBand: Object.fromEntries(
    BANDS.map((b) => [
      b,
      {
        pulses: 0,
        onsets: 0,
        subtle: 0,
        transient: 0,
        strength: 0,
        confidence: 0,
        proximity: 0,
        proxN: 0,
        rose: new Array(nBuckets).fill(0),
      },
    ])
  ),
};

const rl = createInterface({ input: createReadStream(file), crlfDelay: Infinity });

for await (const line of rl) {
  if (!line.trim()) continue;
  let frame;
  try {
    frame = JSON.parse(line);
  } catch {
    continue;
  }
  stats.frames++;
  if (stats.firstT === null) stats.firstT = frame.t ?? 0;
  stats.lastT = frame.t ?? stats.lastT;
  if (frame.rate) stats.rates.add(frame.rate);
  if (frame.ch) stats.channels.add(frame.ch);
  if (typeof frame.in === "number" && Number.isFinite(frame.in)) {
    stats.inputDb.min = Math.min(stats.inputDb.min, frame.in);
    stats.inputDb.max = Math.max(stats.inputDb.max, frame.in);
    stats.inputDb.sum += frame.in;
    stats.inputDb.n++;
  }

  for (const p of frame.pulses ?? []) {
    const b = stats.perBand[p.band];
    if (!b) continue;
    stats.pulses++;
    b.pulses++;
    b.strength += p.strength ?? 0;
    b.confidence += p.confidence ?? 0;
    if (p.onset) {
      stats.onsets++;
      b.onsets++;
    }
    if (p.subtle) {
      stats.subtle++;
      b.subtle++;
    }
    if (p.transient) {
      stats.transient++;
      b.transient++;
    }
    if (typeof p.proximity === "number") {
      b.proximity += p.proximity;
      b.proxN++;
    }
    if (typeof p.angle === "number") {
      const idx = Math.min(nBuckets - 1, Math.floor(((p.angle % 360) + 360) % 360 / bucketDeg));
      b.rose[idx]++;
    }
  }
}

const durationS = ((stats.lastT - (stats.firstT ?? 0)) / 1000) || 0;
const pct = (n, d) => (d ? ((n / d) * 100).toFixed(1) + "%" : "—");

console.log(`\nSoundScout session: ${file}`);
console.log("=".repeat(60));
console.log(`Duration        ${durationS.toFixed(1)} s over ${stats.frames} logged frames`);
console.log(`Device          ${[...stats.channels].join("/") || "?"} ch @ ${[...stats.rates].map((r) => r / 1000 + " kHz").join(", ") || "?"}`);
if (stats.inputDb.n) {
  console.log(
    `Capture level   avg ${(stats.inputDb.sum / stats.inputDb.n).toFixed(1)} dBFS ` +
      `(min ${stats.inputDb.min.toFixed(1)}, peak ${stats.inputDb.max.toFixed(1)})`
  );
}
console.log(
  `Pulses          ${stats.pulses} total · ${stats.onsets} onsets · ` +
    `${stats.subtle} green · ${stats.transient} transient`
);
if (durationS > 0) {
  console.log(`Rate            ${(stats.onsets / durationS).toFixed(1)} onsets/s`);
}

console.log("\nPer band");
console.log("-".repeat(60));
for (const b of BANDS) {
  const d = stats.perBand[b];
  if (!d.pulses) {
    console.log(`${b.padEnd(6)} —  no pulses`);
    continue;
  }
  console.log(
    `${b.padEnd(6)} ${String(d.pulses).padStart(7)} pulses  ${pct(d.pulses, stats.pulses).padStart(6)}  ` +
      `onsets ${String(d.onsets).padStart(5)}  green ${pct(d.subtle, d.pulses).padStart(6)}  ` +
      `transient ${pct(d.transient, d.pulses).padStart(6)}  ` +
      `avg str ${(d.strength / d.pulses).toFixed(3)}  conf ${(d.confidence / d.pulses).toFixed(2)}  ` +
      `dist ${d.proxN ? (d.proximity / d.proxN).toFixed(2) : "—"}`
  );
}

console.log(`\nDirection rose (${bucketDeg}° buckets, 0° = front, clockwise)`);
console.log("-".repeat(60));
const maxCount = Math.max(1, ...BANDS.flatMap((b) => stats.perBand[b].rose));
for (let i = 0; i < nBuckets; i++) {
  const from = i * bucketDeg;
  const label = `${String(from).padStart(3)}–${String(from + bucketDeg).padStart(3)}°`;
  const row = BANDS.map((b) => {
    const n = stats.perBand[b].rose[i];
    const bar = "█".repeat(Math.round((n / maxCount) * 14));
    return `${b[0].toUpperCase()} ${bar.padEnd(14)}`;
  }).join(" ");
  const total = BANDS.reduce((a, b) => a + stats.perBand[b].rose[i], 0);
  console.log(`${label}  ${row} ${total}`);
}

const rearBands = BANDS.map((b) => {
  const rose = stats.perBand[b].rose;
  let rear = 0;
  for (let i = 0; i < nBuckets; i++) {
    const mid = i * bucketDeg + bucketDeg / 2;
    if (mid > 120 && mid < 240) rear += rose[i];
  }
  return rear;
});
const rearTotal = rearBands.reduce((a, b) => a + b, 0);
const isStereo = stats.channels.size > 0 && [...stats.channels].every((c) => c <= 2);
let rearNote;
if (rearTotal > 0) {
  rearNote = "surround front/back separation is working.";
} else if (isStereo) {
  rearNote = "zero, as expected on a stereo endpoint — two channels carry no front/back information.";
} else {
  rearNote =
    "zero despite a surround endpoint — either nothing played behind you, or rear channels are not carrying signal.";
}
console.log(`\nRear (120–240°) share: ${pct(rearTotal, stats.pulses)} — ${rearNote}`);
console.log();
