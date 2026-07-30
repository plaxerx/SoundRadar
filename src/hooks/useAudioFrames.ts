import { useEffect, useRef } from "react";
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
  channels: number;
  surround: boolean;
}

/**
 * Subscribes to the backend "audio-frame" event and keeps a mutable state
 * object the canvas reads every animation frame (no React re-renders at 60 Hz).
 */
export function useAudioFrames(): React.MutableRefObject<RadarState> {
  const state = useRef<RadarState>({
    pulses: [],
    updatedAt: 0,
    rearFlashes: [],
    drops: [],
    overall: 0,
    center: 0,
    channels: 0,
    surround: false,
  });

  useEffect(() => {
    const unlisten = listen<AudioFrame>("audio-frame", (event) => {
      const s = state.current;
      const now = performance.now();
      s.overall = event.payload.overall;
      s.center = event.payload.center;
      s.channels = event.payload.channels;
      s.surround = event.payload.surround;
      s.pulses = event.payload.pulses;
      s.updatedAt = now;

      if (event.payload.rearAlert) {
        s.rearFlashes.push(now);
      }
      s.rearFlashes = s.rearFlashes.filter((t) => now - t < 300);

      for (const p of event.payload.pulses) {
        if (p.onset && p.angle !== null && p.strength > 0.08 && !p.subtle) {
          s.drops.push({ angle: p.angle, band: p.band, strength: p.strength, born: now });
        }
      }
      s.drops = s.drops.filter((d) => now - d.born < 800);
      if (s.drops.length > 60) s.drops.splice(0, s.drops.length - 60);
    });
    return () => {
      unlisten.then((f) => f());
    };
  }, []);

  return state;
}
