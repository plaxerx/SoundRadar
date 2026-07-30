export type Band = "low" | "mid" | "high";

/** One directional sound event coming from the analyzer (60 Hz). */
export interface Pulse {
  /** Stable id of the tracked source, for movement trails. 0 = untracked. */
  id: number;
  /** Compass degrees: 0 = front/N, 90 = right/E. Null when direction is unknown (mono). */
  angle: number | null;
  /** 0..1 energy above the adaptive noise floor. */
  strength: number;
  band: Band;
  /** 0..1 — how trustworthy the angle is. Low confidence renders a wide wedge. */
  confidence: number;
  /** True on the frame where this band crossed the threshold (transient). */
  onset: boolean;
  /** Subtle-but-distinct directional sound (e.g. quiet footsteps above
   *  ambience) — the radar's highest-value signal, highlighted in green. */
  subtle: boolean;
}

export interface AudioFrame {
  pulses: Pulse[];
  overall: number;
  /** 0..1 — non-directional (voice/comms) energy shown as a center glow. */
  center: number;
  /** A confident new source just appeared in the rear 120-degree sector. */
  rearAlert: boolean;
  channels: number;
  surround: boolean;
}

export type PaletteName = "default" | "colorblind";
export type ThemeName = "dark" | "light";

export interface Settings {
  device: string | null;
  sensitivity: number;
  /** 0..1 — how strongly rear surround channels are pushed toward the back of the radar. */
  rearBias: number;
  /** Route mono center-panned audio (voice chat like Discord) to a center glow instead of wedges. */
  commsFilter: boolean;
  /** Per-band gain multipliers (0.5..3). Boost low/mid for footsteps and vehicles. */
  lowGain: number;
  midGain: number;
  highGain: number;
  /** 0..1 — lifts faint sounds and lets sustained loud sounds fade out of the radar. */
  faintBoost: number;
  /** 0.3..1.5 — multiplier on needle line thickness. */
  arcWidth: number;
  /** 0..1 — suppresses diffuse ambient sound spread across many directions. */
  ambientFilter: number;
  /** 0..1 — attenuates your own sounds (front-centered and near-max loudness). */
  selfFilter: number;
  /** Red flash from center to rim when a faint source appears behind you. */
  rearAlert: boolean;
  /** "wedges" = directional bars; "circles" = falling dots on distinct sounds
   *  (like a falling-key piano), opacity = intensity. */
  displayMode: "wedges" | "circles";
  /** Write per-frame pulse data to a JSONL file in the config folder for tuning. */
  sessionLog: boolean;
  lowMuted: boolean;
  midMuted: boolean;
  highMuted: boolean;
  radarSize: number;
  opacity: number;
  alwaysOnTop: boolean;
  clickThrough: boolean;
  theme: ThemeName;
  highContrast: boolean;
  palette: PaletteName;
  uiScale: number;
}

export const DEFAULT_SETTINGS: Settings = {
  device: null,
  sensitivity: 0.25,
  rearBias: 0.5,
  commsFilter: true,
  lowGain: 1,
  midGain: 1,
  highGain: 1,
  faintBoost: 0.7,
  arcWidth: 0.7,
  ambientFilter: 0.6,
  selfFilter: 0.5,
  rearAlert: true,
  displayMode: "wedges",
  sessionLog: false,
  lowMuted: false,
  midMuted: false,
  highMuted: false,
  radarSize: 350,
  opacity: 1,
  alwaysOnTop: true,
  clickThrough: false,
  theme: "dark",
  highContrast: false,
  palette: "default",
  uiScale: 1,
};

export const PALETTES: Record<PaletteName, Record<Band, string>> = {
  default: { low: "#ff8c42", mid: "#ffd166", high: "#4cc9f0" },
  // Okabe–Ito colors, distinguishable under the common color-vision deficiencies.
  colorblind: { low: "#e69f00", mid: "#f0e442", high: "#56b4e9" },
};
