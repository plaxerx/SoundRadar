export type Band = "low" | "mid" | "high";

/** One directional sound event coming from the analyzer (60 Hz). */
export interface Pulse {
  /** Stable id of the tracked source. 0 = untracked. */
  id: number;
  /** Compass degrees: 0 = front/N, 90 = right/E. Null when direction is unknown (mono). */
  angle: number | null;
  /** 0..1 energy above the adaptive noise floor. */
  strength: number;
  band: Band;
  /** 0..1 — how trustworthy the angle is. */
  confidence: number;
  /** True on the frame this source (re-)attacked — drives falling circles. */
  onset: boolean;
  /** Sustained faint directional sound (ambience-adjacent), drawn in green. */
  subtle: boolean;
  /** 0 = only low frequencies survive (distant), 1 = highs present (close). */
  proximity: number;
  /** Sharp attack (step, shot, impact) rather than a sustained tone. */
  transient: boolean;
}

/** Bearing in degrees (0 = front, clockwise) as a clock position. */
export function clockBearing(deg: number): string {
  const d = ((deg % 360) + 360) % 360;
  const totalHalves = Math.round(d / 15) % 24; // 24 half-hour steps
  const h = Math.floor(totalHalves / 2);
  const half = totalHalves % 2 === 1;
  const hour = h === 0 ? 12 : h;
  return half ? `${hour}:30` : `${hour}:00`;
}

/** Coarse distance word from the HF/LF proximity estimate. */
export function proximityLabel(p: number): string {
  if (p > 0.55) return "close";
  if (p > 0.28) return "mid";
  return "far";
}

export interface AudioFrame {
  pulses: Pulse[];
  overall: number;
  /** 0..1 — non-positional (voice/music) energy shown as a center glow. */
  center: number;
  /** A faint new source just appeared in the rear 120-degree sector. */
  rearAlert: boolean;
  channels: number;
  surround: boolean;
  /** 0..1 capture level (−90..0 dBFS) — proves audio is reaching the app. */
  inputLevel: number;
  inputDb: number;
  sampleRate: number;
  fftSize: number;
  bandLevels: [number, number, number];
}

export type PaletteName = "default" | "colorblind" | "custom";
export type ThemeName = "dark" | "light";
export type DisplayMode = "wedges" | "circles";

export interface Settings {
  device: string | null;
  /** 0..1 — lowers the detection gate in dB (not an input gain). */
  sensitivity: number;
  /** 0..1 — pushes rear surround channels further behind you (surround only). */
  rearBias: number;
  /** Route non-positional (centered/correlated) audio to the center dot. */
  commsFilter: boolean;
  /** Per-band weighting 0.5..3, applied as a gate offset in dB. */
  lowGain: number;
  midGain: number;
  highGain: number;
  /** 0..1 — widens the green channel and makes those sources hold longer. */
  faintBoost: number;
  /** 0..1 — suppresses diffuse sound spread across many directions. */
  ambientFilter: number;
  /** 0..1 — attenuates your own sounds (front-centered and near-max loudness). */
  selfFilter: number;
  /** 0..1 — wedge width, mapped to 1°..20°. */
  arcWidth: number;
  /** Red flash when a faint source appears behind you (surround only). */
  rearAlert: boolean;
  displayMode: DisplayMode;
  /** ms a contact marker stays on the radar after its last hit (0 = off). */
  contactHoldMs: number;
  /** Show the clock ring and the bearing readout for the priority contact. */
  bearingReadout: boolean;
  /** 0..1 — dims sustained sources so impact-like events stand out. */
  transientFocus: number;
  /** Draw contacts closer to centre when they are acoustically near. */
  proximityRings: boolean;
  /** Write per-frame pulse data to a JSONL file in the config folder. */
  sessionLog: boolean;
  lowMuted: boolean;
  midMuted: boolean;
  highMuted: boolean;
  radarSize: number;
  opacity: number;
  alwaysOnTop: boolean;
  clickThrough: boolean;
  startWithWindows: boolean;
  theme: ThemeName;
  highContrast: boolean;
  palette: PaletteName;
  colorLow: string;
  colorMid: string;
  colorHigh: string;
  colorSmart: string;
  uiScale: number;
}

export const DEFAULT_SETTINGS: Settings = {
  device: null,
  sensitivity: 0.5,
  rearBias: 0.5,
  commsFilter: true,
  lowGain: 1,
  midGain: 1,
  highGain: 1,
  faintBoost: 0.35,
  ambientFilter: 0.6,
  selfFilter: 0.4,
  arcWidth: 0.28,
  rearAlert: true,
  displayMode: "wedges",
  contactHoldMs: 4000,
  bearingReadout: true,
  transientFocus: 0.75,
  proximityRings: true,
  sessionLog: false,
  lowMuted: false,
  midMuted: false,
  highMuted: false,
  radarSize: 350,
  opacity: 1,
  alwaysOnTop: true,
  clickThrough: false,
  startWithWindows: false,
  theme: "dark",
  highContrast: false,
  palette: "default",
  colorLow: "#ff8c42",
  colorMid: "#ffd166",
  colorHigh: "#4cc9f0",
  colorSmart: "#3dd68c",
  uiScale: 1,
};

/**
 * Wedge angle in degrees for a given arcWidth setting (1°..20°).
 *
 * Capped at 20° — a fifth of the old ceiling — because a mark wider than that
 * stops being a bearing and becomes a region. One physical sound should occupy
 * roughly a 24th of the circle at most.
 */
export const WEDGE_MIN_DEG = 1;
export const WEDGE_MAX_DEG = 20;
export function wedgeDegrees(arcWidth: number): number {
  return WEDGE_MIN_DEG + (WEDGE_MAX_DEG - WEDGE_MIN_DEG) * Math.max(0, Math.min(1, arcWidth));
}

export interface RadarColors {
  low: string;
  mid: string;
  high: string;
  /** Green "smart" channel: sustained faint directional sound. */
  smart: string;
  /** Rear-alert ring + the forward chevron. */
  alert: string;
}

const BUILT_IN: Record<"default" | "colorblind", RadarColors> = {
  default: {
    low: "#ff8c42",
    mid: "#ffd166",
    high: "#4cc9f0",
    smart: "#3dd68c",
    alert: "#ff2b2b",
  },
  // Okabe–Ito. The smart channel moves off green entirely: green vs orange /
  // yellow is the classic deuteranopia confusion, and this is an accessibility
  // tool — reddish-purple stays distinct from every other mark here.
  colorblind: {
    low: "#e69f00",
    mid: "#f0e442",
    high: "#56b4e9",
    smart: "#cc79a7",
    alert: "#d55e00",
  },
};

export function paletteFor(s: Settings): RadarColors {
  if (s.palette === "custom") {
    return {
      low: s.colorLow,
      mid: s.colorMid,
      high: s.colorHigh,
      smart: s.colorSmart,
      alert: BUILT_IN.default.alert,
    };
  }
  return BUILT_IN[s.palette] ?? BUILT_IN.default;
}
