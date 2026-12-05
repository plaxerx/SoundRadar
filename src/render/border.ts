/**
 * Draws the sound border: light along the screen edges where sounds are.
 *
 * Direction → screen position: a ray from the screen centre at the sound's
 * angle, on a screen squashed to a square. Ahead is the top centre, right is
 * the middle of the right edge, behind is the bottom centre, and 45° lands
 * exactly in a corner whatever the aspect ratio. So the front speakers of a
 * 7.1 layout (±30°) sit on the top edge, the sides (±90°) mid-height, and the
 * rears (±150°) on the bottom edge.
 *
 * Every texel of the border is drawn from its own screen position (its angle,
 * and its distance to the nearest enabled edge), so the four separate edge
 * windows join seamlessly at the corners, and the settings preview draws with
 * exactly the same code.
 */

import type { Category, Scene } from "../types";

export interface RenderParams {
  intensity: number;
  spreadDeg: number;
  softness: number;
  dynamicDepth: boolean;
  idleGlow: number;
  sustainedGain: number;
}

export interface Region {
  x: number;
  y: number;
  w: number;
  h: number;
}

const BINS = 720; // 0.5° per bin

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

export class BorderRenderer {
  private canvas: HTMLCanvasElement;
  private ctx: CanvasRenderingContext2D;
  private tex: HTMLCanvasElement;
  private texCtx: CanvasRenderingContext2D;
  private image: ImageData | null = null;
  private phiIdx = new Int16Array(0);
  private depthN = new Float32Array(0);
  private tw = 0;
  private th = 0;
  private lutI = new Float32Array(BINS);
  private lutR = new Float32Array(BINS);
  private lutG = new Float32Array(BINS);
  private lutB = new Float32Array(BINS);
  private blank = false;

  constructor(canvas: HTMLCanvasElement) {
    this.canvas = canvas;
    this.ctx = canvas.getContext("2d")!;
    this.tex = document.createElement("canvas");
    this.texCtx = this.tex.getContext("2d")!;
  }

  /**
   * @param region  part of the monitor this canvas shows, in monitor pixels
   * @param texel   monitor pixels per texture texel (bigger = cheaper, softer)
   */
  setGeometry(
    monW: number,
    monH: number,
    depth: number,
    edges: [boolean, boolean, boolean, boolean],
    region: Region,
    texel: number,
  ) {
    const tw = Math.max(1, Math.ceil(region.w / texel));
    const th = Math.max(1, Math.ceil(region.h / texel));
    this.tw = tw;
    this.th = th;
    this.tex.width = tw;
    this.tex.height = th;
    this.image = this.texCtx.createImageData(tw, th);
    this.phiIdx = new Int16Array(tw * th);
    this.depthN = new Float32Array(tw * th);
    const sx = region.w / tw;
    const sy = region.h / th;
    for (let j = 0; j < th; j++) {
      for (let i = 0; i < tw; i++) {
        const X = region.x + (i + 0.5) * sx;
        const Y = region.y + (j + 0.5) * sy;
        let d = Infinity;
        if (edges[0]) d = Math.min(d, Y);
        if (edges[1]) d = Math.min(d, monH - Y);
        if (edges[2]) d = Math.min(d, X);
        if (edges[3]) d = Math.min(d, monW - X);
        const k = j * tw + i;
        if (d > depth) {
          this.depthN[k] = -1;
          continue;
        }
        this.depthN[k] = Math.max(0, d / depth);
        this.phiIdx[k] = Math.round(angleAt(X, Y, monW, monH) * 2) % BINS;
      }
    }
    this.blank = false;
  }

  private addLight(centerDeg: number, sigma: number, amp: number, rgb: [number, number, number]) {
    if (amp <= 0.001) return;
    const center = ((centerDeg % 360) + 360) % 360;
    const reach = Math.min(180, sigma * 3);
    const c = Math.round(center * 2);
    const span = Math.ceil(reach * 2);
    for (let o = -span; o <= span; o++) {
      const bin = (((c + o) % BINS) + BINS) % BINS;
      const d = o / 2;
      const w = amp * Math.exp(-0.5 * (d / sigma) * (d / sigma));
      this.lutI[bin] += w;
      this.lutR[bin] += w * rgb[0];
      this.lutG[bin] += w * rgb[1];
      this.lutB[bin] += w * rgb[2];
    }
  }

  render(scene: Scene | null, cats: CategoryStyle[], p: RenderParams) {
    if (!this.image) return;
    this.lutI.fill(0);
    this.lutR.fill(0);
    this.lutG.fill(0);
    this.lutB.fill(0);
    const sigmaBase = Math.max(2, p.spreadDeg / 2);
    let peak = 0;
    if (scene) {
      for (const s of scene.sources) {
        const st = cats[s.category];
        if (!st || !st.enabled) continue;
        const amp = s.strength * st.brightness;
        this.addLight(s.angle, sigmaBase * (1 + 0.8 * s.spread), amp, st.rgb);
      }
      const sc = scene.sustainedCategory;
      const sst = sc !== null && sc !== undefined ? cats[sc] : undefined;
      if (sst && sst.enabled && scene.sustained.length && p.sustainedGain > 0) {
        const n = scene.sustained.length;
        const step = 360 / n;
        for (let k = 0; k < n; k++) {
          const v = scene.sustained[k] * p.sustainedGain * sst.brightness * 1.6;
          if (v > 0.01) this.addLight(k * step, Math.max(step, sigmaBase * 0.6), v, sst.rgb);
        }
      }
    }
    if (p.idleGlow > 0) {
      for (let b = 0; b < BINS; b++) {
        this.lutI[b] += p.idleGlow;
        this.lutR[b] += p.idleGlow * 148;
        this.lutG[b] += p.idleGlow * 163;
        this.lutB[b] += p.idleGlow * 184;
      }
    }
    for (let b = 0; b < BINS; b++) peak = Math.max(peak, this.lutI[b]);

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
    const gamma = 0.15 + 2.6 * p.softness;
    const intensity = Math.max(0, Math.min(1, p.intensity));
    const n = this.tw * this.th;
    for (let k = 0; k < n; k++) {
      const o = k * 4;
      const dn = this.depthN[k];
      if (dn < 0) {
        data[o + 3] = 0;
        continue;
      }
      const bin = this.phiIdx[k];
      const I = this.lutI[bin];
      if (I < 0.003) {
        data[o + 3] = 0;
        continue;
      }
      const reach = p.dynamicDepth ? 0.3 + 0.7 * Math.min(1, I) : 1;
      const f = dn / reach;
      if (f >= 1) {
        data[o + 3] = 0;
        continue;
      }
      const level = 1 - Math.exp(-2.2 * I);
      const a = level * intensity * Math.pow(1 - f, gamma);
      data[o] = this.lutR[bin] / I;
      data[o + 1] = this.lutG[bin] / I;
      data[o + 2] = this.lutB[bin] / I;
      data[o + 3] = Math.min(255, a * 255);
    }
    this.texCtx.putImageData(this.image, 0, 0);
    this.ctx.clearRect(0, 0, W, H);
    this.ctx.imageSmoothingEnabled = true;
    this.ctx.imageSmoothingQuality = "high";
    this.ctx.drawImage(this.tex, 0, 0, W, H);
  }
}
