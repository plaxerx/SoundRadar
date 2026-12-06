/** Mirrors `settings::Settings` (camelCase). */
export interface Settings {
  captureDevice: string | null;
  passthroughEnabled: boolean;
  passthroughDevice: string | null;
  passthroughVolume: number;
  passthroughBufferMs: number;

  overlayEnabled: boolean;
  monitor: string | null;
  depthPx: number;
  intensity: number;
  barLengthPx: number;
  barFadePx: number;
  idleGlow: number;
  edgeTop: boolean;
  edgeBottom: boolean;
  edgeLeft: boolean;
  edgeRight: boolean;
  holdMs: number;
  fadeMs: number;
  maxSources: number;
  sustainedLayer: boolean;
  sustainedGain: number;

  sensitivity: number;
  hideOwn: number;
  classifyMs: number;
  profile: string;

  startWithWindows: boolean;
  startMinimized: boolean;
  configVersion: number;
}

export interface Category {
  id: string;
  label: string;
  color: string;
  enabled: boolean;
  brightness: number;
  priority: number;
  holdScale: number;
  description: string;
}

export interface Rule {
  category: string;
  when: Record<string, [number | null, number | null]>;
  note: string;
}

export interface Signature {
  id: string;
  category: string;
  name: string;
  shape: number[];
  decayDb: number;
  attackDb: number;
  centroidHz: number;
  examples: number;
  createdUnix: number;
}

export interface Profile {
  id: string;
  name: string;
  version: number;
  notes: string;
  categories: Category[];
  rules: Rule[];
  signatures: Signature[];
  fallbackCategory: string;
  sustainedCategory: string;
  matchThreshold: number;
}

export interface ProfileInfo {
  id: string;
  name: string;
  builtin: boolean;
}

export interface SourceView {
  id: number;
  /** Degrees: 0 = ahead, 90 = right, ±180 = behind. */
  angle: number;
  strength: number;
  category: number;
  spread: number;
  hits: number;
}

export interface LearnView {
  category: string;
  name: string;
  count: number;
}

export interface Scene {
  t: number;
  sources: SourceView[];
  /** 72 sectors of 5°, clockwise from ahead; empty when nothing sustained. */
  sustained: number[];
  sustainedCategory: number | null;
  channelDb: number[];
  live: boolean;
  test: boolean;
  learning: LearnView | null;
}

export interface Features {
  levelDbfs: number;
  attackDb: number;
  lfRatio: number;
  hfRatio: number;
  centroidHz: number;
  flatness: number;
  decayDb: number;
  diffuse: number;
  bands: number;
  shape: number[];
}

export interface SoundEvent {
  id: number;
  t: number;
  angle: number;
  intensity: number;
  category: number;
  signature: string | null;
  score: number;
  own: boolean;
  features: Features;
}

export interface PassStatus {
  device: string;
  ok: boolean;
  channels: number;
  sampleRate: number;
  error: string | null;
  underruns: number;
}

export interface Status {
  captureDevice: string | null;
  captureOk: boolean;
  channels: number;
  sampleRate: number;
  layout: string;
  channelNames: string[];
  error: string | null;
  passthrough: PassStatus | null;
  recording: string | null;
}

export interface DeviceInfo {
  name: string;
  channels: number;
  sampleRate: number;
  isDefault: boolean;
  isVirtual: boolean;
}

export interface MonitorInfo {
  id: string;
  label: string;
  x: number;
  y: number;
  width: number;
  height: number;
  scale: number;
  primary: boolean;
}

export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface OverlayGeometry {
  monitorWidth: number;
  monitorHeight: number;
  depth: number;
  edges: [boolean, boolean, boolean, boolean];
  rects: Record<string, Rect>;
}

export interface ChannelTestStep {
  index: number;
  name: string;
  angle: number | null;
  done: boolean;
  error: string | null;
}

/** Bearing (0 = ahead, clockwise) as a clock position, e.g. "4:30". */
export function clockBearing(deg: number): string {
  const d = ((deg % 360) + 360) % 360;
  const halves = Math.round(d / 15) % 24;
  const h = Math.floor(halves / 2);
  return `${h === 0 ? 12 : h}:${halves % 2 ? "30" : "00"}`;
}
