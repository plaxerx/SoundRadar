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

export interface RadarState {
  /** Latest analyzer frame's pulses (already smoothed/tracked by the backend). */
  pulses: Pulse[];
  /** performance.now() when the last frame arrived. */
  updatedAt: number;
  /** born-timestamps of rear-alert flashes. */
  rearFlashes: number[];
  /** Falling circles (for the "circles" display mode). */
  drops: Drop[];
  overall: number;
  center: number;
  surround: boolean;
}

/**
 * Capture health, surfaced so a blank radar can be told apart from a broken
 * capture — the single most important diagnostic for a user who cannot hear
 * whether audio is playing.
 */
export interface AudioStatus {
  inputLevel: number;
  inputDb: number;
  sampleRate: number;
  fftSize: number;
  channels: number;
  surround: boolean;
  bandLevels: [number, number, number];
  /** ms since the capture last carried meaningful signal. */
  silentMs: number;
  /** False until the first frame arrives (backend not running / no device). */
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
/** Status is mirrored into React at this interval; frames stay at 60 Hz. */
const STATUS_INTERVAL_MS = 200;

export function useAudioFrames(): {
  state: React.MutableRefObject<RadarState>;
  status: AudioStatus;
} {
  const state = useRef<RadarState>({
    pulses: [],
    updatedAt: 0,
    rearFlashes: [],
    drops: [],
    overall: 0,
    center: 0,
    surround: false,
  });

  const [status, setStatus] = useState<AudioStatus>(INITIAL_STATUS);
  // Written on every frame, published to React on a timer.
  const latest = useRef<AudioStatus>(INITIAL_STATUS);
  const lastSound = useRef<number>(performance.now());
  const lastFrame = useRef<number>(0);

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
        if (p.onset && p.angle !== null && p.strength > 0.08 && !p.subtle) {
          s.drops.push({ angle: p.angle, band: p.band, strength: p.strength, born: now });
        }
      }
      s.drops = s.drops.filter((d) => now - d.born < 800);
      if (s.drops.length > 60) s.drops.splice(0, s.drops.length - 60);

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
      // No frames at all means the analyzer thread isn't delivering.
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
