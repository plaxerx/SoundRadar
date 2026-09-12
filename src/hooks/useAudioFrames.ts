import { useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import type { AudioFrame, Band, Pulse } from "../types";

/** A falling-circle drop spawned by a distinct sound onset. */
export interface Drop {
  angle: number;
  band: Band;
  strength: number;
  born: number;
}

/**
 * A directional event held on screen after the sound itself has decayed.
 *
 * A footstep is over in well under a second; if the mark dies with the sound
 * you have to already be looking at the radar to catch it. Contacts persist so
 * you can glance over *after* something happened and still be pointed at it.
 */
export interface Contact {
  id: number;
  /** Smoothed bearing, degrees, 0 = front, clockwise. */
  angle: number;
  band: Band;
  /** Loudest hit seen for this contact. */
  strength: number;
  /** 0 = distant (low frequencies only), 1 = close. */
  proximity: number;
  confidence: number;
  /** Number of hits merged into this contact — a repeating source. */
  hits: number;
  born: number;
  lastHit: number;
  /** Ranking used to pick the one the bearing readout points at. */
  score: number;
}

export interface RadarState {
  pulses: Pulse[];
  updatedAt: number;
  rearFlashes: number[];
  drops: Drop[];
  contacts: Contact[];
  overall: number;
  center: number;
  surround: boolean;
}

export interface AudioStatus {
  inputLevel: number;
  inputDb: number;
  sampleRate: number;
  fftSize: number;
  channels: number;
  surround: boolean;
  bandLevels: [number, number, number];
  silentMs: number;
  receiving: boolean;
}

const INITIAL_STATUS: AudioStatus = {
  inputLevel: 0,
  inputDb: -120,
  sampleRate: 0,
  fftSize: 0,
  channels: 0,
  surround: false,
  bandLevels: [0, 0, 0],
  silentMs: 0,
  receiving: false,
};

/** Below this capture level we treat the input as silent. ≈ −80 dBFS. */
const SILENCE_LEVEL = 0.11;
const STATUS_INTERVAL_MS = 200;
/** Hits within this angle and window fold into one contact. */
const MERGE_DEG = 22;
const MERGE_MS = 1600;
/** Hard ceiling; the renderer applies the user's shorter hold on top. */
const CONTACT_MAX_MS = 10000;
const MAX_CONTACTS = 12;

/** Signed shortest rotation from `from` to `to`, in (−180, 180]. */
function signedAngleDelta(from: number, to: number): number {
  const d = (((to - from) % 360) + 540) % 360 - 180;
  return d === -180 ? 180 : d;
}

function angularDistance(a: number, b: number): number {
  const d = Math.abs(((a - b) % 360) + 360) % 360;
  return d > 180 ? 360 - d : d;
}

/**
 * Rank contacts for the bearing readout.
 *
 * Deliberately favours *quiet, repeating* sources: a loud nearby shot is
 * already obvious, whereas a repeating faint contact is someone moving on you
 * and is the thing worth being pointed at.
 */
function scoreContact(c: Contact, now: number): number {
  const ageS = (now - c.lastHit) / 1000;
  const recency = Math.exp(-ageS / 2.5);
  const repetition = 1 + 0.6 * Math.min(c.hits, 5) / 5;
  const trust = 0.6 + 0.4 * c.confidence;
  const quietBonus = 1.35 - 0.5 * Math.min(1, c.strength);
  return recency * repetition * trust * quietBonus;
}

export function useAudioFrames(): {
  state: React.MutableRefObject<RadarState>;
  status: AudioStatus;
} {
  const state = useRef<RadarState>({
    pulses: [],
    updatedAt: 0,
    rearFlashes: [],
    drops: [],
    contacts: [],
    overall: 0,
    center: 0,
    surround: false,
  });

  const [status, setStatus] = useState<AudioStatus>(INITIAL_STATUS);
  const latest = useRef<AudioStatus>(INITIAL_STATUS);
  const lastSound = useRef<number>(performance.now());
  const lastFrame = useRef<number>(0);
  const nextContactId = useRef(1);

  useEffect(() => {
    const unlisten = listen<AudioFrame>("audio-frame", (event) => {
      const s = state.current;
      const f = event.payload;
      const now = performance.now();

      s.overall = f.overall;
      s.center = f.center;
      s.surround = f.surround;
      s.pulses = f.pulses;
      s.updatedAt = now;

      if (f.rearAlert) s.rearFlashes.push(now);
      s.rearFlashes = s.rearFlashes.filter((t) => now - t < 300);

      for (const p of f.pulses) {
        if (!p.onset || p.angle === null || p.strength <= 0.08 || p.subtle) continue;

        s.drops.push({ angle: p.angle, band: p.band, strength: p.strength, born: now });

        // Impact-like events become contacts; sustained tones do not, so a
        // running engine never buries the step that matters.
        if (!p.transient) continue;
        const existing = s.contacts.find(
          (c) =>
            c.band === p.band &&
            now - c.lastHit < MERGE_MS &&
            angularDistance(c.angle, p.angle!) < MERGE_DEG
        );
        if (existing) {
          // Shortest way round: a rear contact at 175° receiving a hit at
          // −175° must move 10°, not swing 350° to the wrong side of the radar.
          existing.angle += signedAngleDelta(existing.angle, p.angle) * 0.35;
          existing.strength = Math.max(existing.strength, p.strength);
          existing.proximity += (p.proximity - existing.proximity) * 0.4;
          existing.confidence = Math.max(existing.confidence, p.confidence);
          existing.hits += 1;
          existing.lastHit = now;
        } else {
          s.contacts.push({
            id: nextContactId.current++,
            angle: p.angle,
            band: p.band,
            strength: p.strength,
            proximity: p.proximity,
            confidence: p.confidence,
            hits: 1,
            born: now,
            lastHit: now,
            score: 0,
          });
        }
      }

      s.drops = s.drops.filter((d) => now - d.born < 800);
      if (s.drops.length > 60) s.drops.splice(0, s.drops.length - 60);

      s.contacts = s.contacts.filter((c) => now - c.lastHit < CONTACT_MAX_MS);
      for (const c of s.contacts) c.score = scoreContact(c, now);
      if (s.contacts.length > MAX_CONTACTS) {
        s.contacts.sort((a, b) => b.score - a.score);
        s.contacts.length = MAX_CONTACTS;
      }

      if (f.inputLevel > SILENCE_LEVEL) lastSound.current = now;
      lastFrame.current = now;
      latest.current = {
        inputLevel: f.inputLevel,
        inputDb: f.inputDb,
        sampleRate: f.sampleRate,
        fftSize: f.fftSize,
        channels: f.channels,
        surround: f.surround,
        bandLevels: f.bandLevels,
        silentMs: now - lastSound.current,
        receiving: true,
      };
    });
    return () => {
      unlisten.then((fn) => fn());
    };
  }, []);

  useEffect(() => {
    const id = window.setInterval(() => {
      const now = performance.now();
      const stale = lastFrame.current === 0 || now - lastFrame.current > 1500;
      setStatus({
        ...latest.current,
        silentMs: now - lastSound.current,
        receiving: !stale,
      });
    }, STATUS_INTERVAL_MS);
    return () => window.clearInterval(id);
  }, []);

  return { state, status };
}
