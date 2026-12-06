/**
 * Draws the sound border: a thin hard bar along the screen edges, lit where
 * sounds are.
 *
 * Direction → screen position: a ray from the screen centre at the sound's
 * angle, on a screen squashed to a square. Ahead is the top centre, right is
 * the middle of the right edge, behind is the bottom centre, and 45° lands
 * exactly in a corner whatever the aspect ratio. So the front speakers of a
 * 7.1 layout (±30°) sit on the top edge, the sides (±90°) mid-height, and the
 * rears (±150°) on the bottom edge.
 *
 * Each sound is a solid segment of the bar, `barLengthPx` long and centred on
 * that point, with a short, steep fade (`barFadePx`) at each end. Lengths are
 * measured along the perimeter in monitor pixels, so a bar turns a corner
 * without changing length. Across its thickness the bar is solid.
 *
 * Every texel of the border is drawn from its own screen position, so the
 * four separate edge windows join seamlessly at the corners, and the settings
 * preview draws with exactly the same code.
 */

import type { Category, Scene } from "../types";

export interface RenderParams {
  /** Opacity of a fully lit bar, 0–1. */
  intensity: number;
  barLengthPx: number;
  barFadePx: number;
  idleGlow: number;
  sustainedGain: number;
}

export interface Region {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** Perimeter resolution: monitor pixels per lookup bin. */
const BIN_PX = 2;
const SECTORS_FALLBACK = 72;

export interface CategoryStyle {
  rgb: [number, number, number];
  brightness: number;
  enabled: boolean;
}

export function hexToRgb(hex: string): [number, number, number] {
  const m = /^#?([0-9a-f]{6})$/i.exec(hex.trim());
  if (!m) return [255, 255, 255];
  const n = parseInt(m[1], 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}

export function styles(categories: Category[]): CategoryStyle[] {
  return categories.map((c) => ({
    rgb: hexToRgb(c.color),
    brightness: c.brightness,
    enabled: c.enabled,
  }));
}

/** Screen angle of a monitor point, degrees in [0, 360). */
export function angleAt(x: number, y: number, monW: number, monH: number): number {
  const nx = (x - monW / 2) / (monW / 2);
  const ny = (y - monH / 2) / (monH / 2);
  const a = (Math.atan2(nx, -ny) * 180) / Math.PI;
  return (a + 360) % 360;
}

/**
 * Where the ray at `deg` meets the monitor's edge, as a distance along the
 * perimeter in pixels, clockwise from the top centre. Range [0, 2W + 2H).
 */
export function perimeterAt(deg: number, monW: number, monH: number): number {
  const a = (deg * Math.PI) / 180;
  let nx = Math.sin(a);
  let ny = -Math.cos(a);
  const m = Math.max(Math.abs(nx), Math.abs(ny), 1e-9);
  nx /= m;
  ny /= m;
  const X = (monW / 2) * (1 + nx);
  const Y = (monH / 2) * (1 + ny);
  const P = 2 * (monW + monH);
  let s: number;
  if (Math.abs(ny) >= Math.abs(nx)) {
    s = ny < 0 ? X - monW / 2 : monW / 2 + monH + (monW - X);
  } else {
    s = nx > 0 ? monW / 2 + Y : monW / 2 + monH + monW + (monH - Y);
  }
  return ((s % P) + P) % P;
}

export class BorderRenderer {
  private canvas: HTMLCanvasElement;
  private ctx: CanvasRenderingContext2D;
  private tex: HTMLCanvasElement;
  private texCtx: CanvasRenderingContext2D;
  private image: ImageData | null = null;
  /** Perimeter bin of each texel, or -1 outside the bar. */
  private binOf = new Int32Array(0);
  /** Direction (degrees) of each perimeter bin, for the sustained layer. */
  private binAngle = new Float32Array(0);
  private bins = 0;
  private monW = 1;
  private monH = 1;
  private tw = 0;
  private th = 0;
  private lutA = new Float32Array(0);
  private lutW = new Float32Array(0);
  private lutR = new Float32Array(0);
  private lutG = new Float32Array(0);
  private lutB = new Float32Array(0);
  private blank = false;

  constructor(canvas: HTMLCanvasElement) {
    this.canvas = canvas;
    this.ctx = canvas.getContext("2d")!;
    this.tex = document.createElement("canvas");
    this.texCtx = this.tex.getContext("2d")!;
  }

  /**
   * @param region  part of the monitor this canvas shows, in monitor pixels
   * @param texel   monitor pixels per texture texel (bigger = cheaper)
   */
  setGeometry(
    monW: number,
    monH: number,
    depth: number,
    edges: [boolean, boolean, boolean, boolean],
    region: Region,
    texel: number,
  ) {
    this.monW = monW;
    this.monH = monH;
    const bins = Math.max(8, Math.ceil((2 * (monW + monH)) / BIN_PX));
    if (bins !== this.bins) {
      this.bins = bins;
      this.lutA = new Float32Array(bins);
      this.lutW = new Float32Array(bins);
      this.lutR = new Float32Array(bins);
      this.lutG = new Float32Array(bins);
      this.lutB = new Float32Array(bins);
      this.binAngle = new Float32Array(bins);
      // Invert perimeterAt numerically: walk the angle finely and record the
      // direction that lands in each bin.
      const steps = bins * 4;
      for (let k = 0; k < steps; k++) {
        const deg = (k * 360) / steps;
        const b = Math.floor(perimeterAt(deg, monW, monH) / BIN_PX) % bins;
        this.binAngle[b] = deg;
      }
    }
    const tw = Math.max(1, Math.ceil(region.w / texel));
    const th = Math.max(1, Math.ceil(region.h / texel));
    this.tw = tw;
    this.th = th;
    this.tex.width = tw;
    this.tex.height = th;
    this.image = this.texCtx.createImageData(tw, th);
    this.binOf = new Int32Array(tw * th);
    const sx = region.w / tw;
    const sy = region.h / th;
    for (let j = 0; j < th; j++) {
      for (let i = 0; i < tw; i++) {
        const X = region.x + (i + 0.5) * sx;
        const Y = region.y + (j + 0.5) * sy;
        // Nearest enabled edge, and the texel's distance to it.
        let d = Infinity;
        let edge = -1;
        const dist = [Y, monH - Y, X, monW - X];
        for (let e = 0; e < 4; e++) {
          if (edges[e] && dist[e] < d) {
            d = dist[e];
            edge = e;
          }
        }
        const k = j * tw + i;
        if (d > depth) {
          this.binOf[k] = -1;
          continue;
        }
        // Position along the perimeter, measured straight across from that
        // edge (not along the ray to the screen centre), so a bar's ends are
        // square to the edge however thick the bar is.
        const x = Math.min(monW, Math.max(0, X));
        const y = Math.min(monH, Math.max(0, Y));
        const P = 2 * (monW + monH);
        let s: number;
        if (edge === 0) s = x - monW / 2;
        else if (edge === 3) s = monW / 2 + y;
        else if (edge === 1) s = monW / 2 + monH + (monW - x);
        else s = monW / 2 + monH + monW + (monH - y);
        s = ((s % P) + P) % P;
        this.binOf[k] = Math.floor(s / BIN_PX) % bins;
      }
    }
    this.blank = false;
  }

  /** Adds weight `w(bin)` of colour `rgb`; opacity is the strongest weight. */
  private put(bin: number, w: number, rgb: [number, number, number]) {
    if (w <= 0.001) return;
    if (w > this.lutA[bin]) this.lutA[bin] = w;
    this.lutW[bin] += w;
    this.lutR[bin] += w * rgb[0];
    this.lutG[bin] += w * rgb[1];
    this.lutB[bin] += w * rgb[2];
  }

  /** A solid segment with steep ends, centred on direction `deg`. */
  private addBar(deg: number, lengthPx: number, fadePx: number, amp: number, rgb: [number, number, number]) {
    if (amp <= 0.001) return;
    const n = this.bins;
    const c = perimeterAt(deg, this.monW, this.monH) / BIN_PX;
    const half = Math.max(1, lengthPx / 2 / BIN_PX);
    const fade = Math.max(0, fadePx / BIN_PX);
    const reach = Math.min(n / 2, Math.ceil(half + fade));
    const c0 = Math.floor(c);
    for (let o = -reach; o <= reach; o++) {
      const d = Math.abs(c0 + o + 0.5 - c);
      let w: number;
      if (d <= half) w = 1;
      else if (fade > 0 && d < half + fade) {
        const t = 1 - (d - half) / fade;
        w = t * t;
      } else continue;
      this.put((((c0 + o) % n) + n) % n, w * amp, rgb);
    }
  }

  render(scene: Scene | null, cats: CategoryStyle[], p: RenderParams) {
    if (!this.image) return;
    const n = this.bins;
    this.lutA.fill(0);
    this.lutW.fill(0);
    this.lutR.fill(0);
    this.lutG.fill(0);
    this.lutB.fill(0);
    if (scene) {
      for (const s of scene.sources) {
        const st = cats[s.category];
        if (!st || !st.enabled) continue;
        // Faint sounds still get a clearly visible bar; the envelope (hold,
        // then fade) takes it to zero.
        const amp = Math.sqrt(Math.min(1, s.strength * 1.6)) * Math.min(1, st.brightness);
        const length = p.barLengthPx * (1 + 0.5 * Math.min(1, s.spread));
        this.addBar(s.angle, length, p.barFadePx, amp, st.rgb);
      }
      const sc = scene.sustainedCategory;
      const sst = sc !== null && sc !== undefined ? cats[sc] : undefined;
      const sus = scene.sustained;
      if (sst && sst.enabled && sus.length && p.sustainedGain > 0) {
        const m = sus.length || SECTORS_FALLBACK;
        const step = 360 / m;
        for (let b = 0; b < n; b++) {
          // Linear interpolation between sector centres.
          const x = this.binAngle[b] / step;
          const k0 = Math.floor(x);
          const f = x - k0;
          const v0 = sus[((k0 % m) + m) % m];
          const v1 = sus[(((k0 + 1) % m) + m) % m];
          const v = (v0 * (1 - f) + v1 * f) * p.sustainedGain * sst.brightness * 1.6;
          if (v > 0.02) this.put(b, Math.min(1, v), sst.rgb);
        }
      }
    }
    if (p.idleGlow > 0) {
      for (let b = 0; b < n; b++) this.put(b, p.idleGlow, [148, 163, 184]);
    }
    let peak = 0;
    for (let b = 0; b < n; b++) peak = Math.max(peak, this.lutA[b]);

    const W = this.canvas.width;
    const H = this.canvas.height;
    if (peak < 0.003) {
      if (!this.blank) {
        this.ctx.clearRect(0, 0, W, H);
        this.blank = true;
      }
      return;
    }
    this.blank = false;

    const data = this.image.data;
    const opacity = Math.max(0, Math.min(1, p.intensity));
    const count = this.tw * this.th;
    for (let k = 0; k < count; k++) {
      const o = k * 4;
      const bin = this.binOf[k];
      const A = bin < 0 ? 0 : this.lutA[bin];
      if (A < 0.003) {
        data[o + 3] = 0;
        continue;
      }
      const Wt = this.lutW[bin];
      data[o] = this.lutR[bin] / Wt;
      data[o + 1] = this.lutG[bin] / Wt;
      data[o + 2] = this.lutB[bin] / Wt;
      data[o + 3] = Math.min(255, Math.min(1, A) * opacity * 255);
    }
    this.texCtx.putImageData(this.image, 0, 0);
    this.ctx.clearRect(0, 0, W, H);
    // Nearest-neighbour keeps the bar's inner edge hard.
    this.ctx.imageSmoothingEnabled = false;
    this.ctx.drawImage(this.tex, 0, 0, W, H);
  }
}
