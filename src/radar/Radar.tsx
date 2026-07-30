import { useEffect, useRef } from "react";
import type { RadarState } from "../hooks/useAudioFrames";
import { PALETTES, type Settings } from "../types";

const FADE_MS = 300;
/** Fall duration of a circle from rim to center in "circles" mode. */
const DROP_MS = 700;
/** Highlight color for subtle-but-distinct directional sounds. */
const SMART_COLOR = "#3dd68c";

interface Props {
  state: React.MutableRefObject<RadarState>;
  settings: Settings;
}

/** Compass degrees (0 = N, clockwise) -> canvas radians. */
function toCanvasAngle(deg: number): number {
  return ((deg - 90) * Math.PI) / 180;
}

export default function Radar({ state, settings }: Props) {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const settingsRef = useRef(settings);
  settingsRef.current = settings;
  // Smoothed display value for the voice/comms center glow.
  const centerGlow = useRef(0);

  useEffect(() => {
    const canvas = canvasRef.current!;
    const ctx = canvas.getContext("2d")!;
    let raf = 0;

    const draw = () => {
      raf = requestAnimationFrame(draw);
      const s = settingsRef.current;
      const dark = s.theme === "dark";
      const hc = s.highContrast;
      const colors = PALETTES[s.palette];

      const dpr = window.devicePixelRatio || 1;
      const w = canvas.clientWidth;
      const h = canvas.clientHeight;
      if (canvas.width !== w * dpr || canvas.height !== h * dpr) {
        canvas.width = w * dpr;
        canvas.height = h * dpr;
      }
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      ctx.clearRect(0, 0, w, h);

      const cx = w / 2;
      const cy = h / 2;
      const R = (Math.min(w, h) / 2) * 0.88;
      const now = performance.now();

      // --- background disc ---
      const bg = ctx.createRadialGradient(cx, cy, 0, cx, cy, R);
      if (dark) {
        bg.addColorStop(0, "rgba(12, 16, 12, 0.92)");
        bg.addColorStop(1, "rgba(6, 9, 6, 0.96)");
      } else {
        bg.addColorStop(0, "rgba(238, 240, 235, 0.94)");
        bg.addColorStop(1, "rgba(215, 219, 210, 0.96)");
      }
      ctx.beginPath();
      ctx.arc(cx, cy, R, 0, Math.PI * 2);
      ctx.fillStyle = bg;
      ctx.fill();

      // --- grid ---
      const grid = dark
        ? `rgba(140, 170, 140, ${hc ? 0.5 : 0.22})`
        : `rgba(60, 80, 60, ${hc ? 0.6 : 0.3})`;
      ctx.strokeStyle = grid;
      ctx.lineWidth = hc ? 1.5 : 1;
      for (const f of [1 / 3, 2 / 3, 1]) {
        ctx.beginPath();
        ctx.arc(cx, cy, R * f, 0, Math.PI * 2);
        ctx.stroke();
      }
      ctx.beginPath();
      ctx.moveTo(cx - R, cy);
      ctx.lineTo(cx + R, cy);
      ctx.moveTo(cx, cy - R);
      ctx.lineTo(cx, cy + R);
      ctx.stroke();

      // --- direction chevrons (this is a first-person view, not a compass) ---
      const chevColor = dark
        ? `rgba(190, 215, 190, ${hc ? 1 : 0.7})`
        : `rgba(40, 55, 40, ${hc ? 1 : 0.75})`;
      const upColor = hc ? "#ff6b6b" : "#e03131";
      const lr = R * 0.93;
      const cs = Math.max(5, R * 0.055);
      drawChevron(ctx, cx, cy - lr, "up", cs, upColor, hc);
      drawChevron(ctx, cx, cy + lr, "down", cs, chevColor, hc);
      drawChevron(ctx, cx - lr, cy, "left", cs, chevColor, hc);
      drawChevron(ctx, cx + lr, cy, "right", cs, chevColor, hc);

      const radarState = state.current;
      const isMuted = (band: string) =>
        (band === "low" && s.lowMuted) ||
        (band === "mid" && s.midMuted) ||
        (band === "high" && s.highMuted);

      // --- directional needles (multiple simultaneous sources per band) ---
      const age = now - radarState.updatedAt;
      if (radarState.updatedAt !== 0 && age <= FADE_MS) {
        const fade = 1 - age / FADE_MS;
        const arcScale = s.arcWidth;
        for (const p of radarState.pulses) {
          if (isMuted(p.band)) continue;
          // In circles mode, transient sounds render as falling drops below;
          // only the green (sustained ambient) layer keeps its wedge.
          if (s.displayMode === "circles" && !p.subtle) continue;
          let alpha = Math.min(1, p.strength * (hc ? 1.4 : 1)) * fade;
          // Green (ambient/sustained) channel stays translucent: 75% max.
          if (p.subtle) alpha = Math.min(alpha, 0.75);
          if (alpha < 0.02) continue;

          // Subtle directional sounds (quiet footsteps above ambience) are
          // the highest-value signal: highlight them in green.
          const color = p.subtle ? SMART_COLOR : colors[p.band];
          if (p.angle === null || p.confidence < 0.05) {
            // Direction unknown: soft omnidirectional glow ring.
            ctx.beginPath();
            ctx.arc(cx, cy, R * 0.55, 0, Math.PI * 2);
            ctx.strokeStyle = hexWithAlpha(color, alpha * 0.35);
            ctx.lineWidth = R * 0.06;
            ctx.stroke();
            continue;
          }

          // Thin solid pie wedge (max 5 degrees total) from center to rim.
          // No confidence display — the user does their own error handling.
          const a = toCanvasAngle(p.angle);
          const half = ((Math.PI / 180) * Math.min(5, 5 * arcScale)) / 2;
          ctx.save();
          ctx.shadowColor = hexWithAlpha(color, alpha * 0.8);
          ctx.shadowBlur = hc ? 3 : 6;
          ctx.beginPath();
          ctx.moveTo(cx, cy);
          ctx.arc(cx, cy, R * 0.97, a - half, a + half);
          ctx.closePath();
          ctx.fillStyle = hexWithAlpha(color, alpha);
          ctx.fill();
          ctx.restore();
        }
      }

      // --- falling circles: distinct sounds drop from rim toward center,
      //     like a falling-key piano. Opacity = intensity. ---
      if (s.displayMode === "circles") {
        for (const d of radarState.drops) {
          if (isMuted(d.band)) continue;
          const t = (now - d.born) / DROP_MS;
          if (t >= 1) continue;
          const a = toCanvasAngle(d.angle);
          const dist = R * (0.95 - 0.78 * t);
          const px = cx + Math.cos(a) * dist;
          const py = cy + Math.sin(a) * dist;
          const loud = Math.min(1, d.strength);
          const alpha = loud * (1 - t * t);
          const dotR = R * (0.014 + 0.03 * loud);
          ctx.save();
          ctx.shadowColor = hexWithAlpha(colors[d.band], alpha * 0.8);
          ctx.shadowBlur = hc ? 3 : 7;
          ctx.beginPath();
          ctx.arc(px, py, dotR, 0, Math.PI * 2);
          ctx.fillStyle = hexWithAlpha(colors[d.band], alpha);
          ctx.fill();
          ctx.restore();
        }
      }

      // --- rear alert: bright red ring racing from center to rim (~180 ms) ---
      if (s.rearAlert) {
        for (const born of radarState.rearFlashes) {
          const t = (now - born) / 180;
          if (t >= 1) continue;
          ctx.beginPath();
          ctx.arc(cx, cy, R * (0.08 + 0.92 * t), 0, Math.PI * 2);
          ctx.strokeStyle = `rgba(255, 43, 43, ${(1 - t) * 0.95})`;
          ctx.lineWidth = 2 + (1 - t) * 6;
          ctx.stroke();
        }
      }

      // --- voice/comms center glow (non-directional sound, e.g. Discord) ---
      centerGlow.current += (radarState.center - centerGlow.current) * 0.25;
      if (centerGlow.current > 0.02) {
        const g = centerGlow.current;
        const glowR = R * (0.12 + 0.1 * g);
        const grad = ctx.createRadialGradient(cx, cy, 0, cx, cy, glowR);
        const gc = dark ? "126, 200, 227" : "30, 110, 140";
        grad.addColorStop(0, `rgba(${gc}, ${0.55 * g})`);
        grad.addColorStop(1, `rgba(${gc}, 0)`);
        ctx.beginPath();
        ctx.arc(cx, cy, glowR, 0, Math.PI * 2);
        ctx.fillStyle = grad;
        ctx.fill();
      }

      // --- center dot (breathes with overall level, no flashing) ---
      const level = Math.min(1, radarState.overall);
      ctx.beginPath();
      ctx.arc(cx, cy, 3 + level * 4, 0, Math.PI * 2);
      ctx.fillStyle = dark
        ? `rgba(190, 220, 190, ${0.5 + level * 0.4})`
        : `rgba(40, 60, 40, ${0.6 + level * 0.4})`;
      ctx.fill();
    };

    raf = requestAnimationFrame(draw);
    return () => cancelAnimationFrame(raf);
  }, [state]);

  return <canvas ref={canvasRef} className="radar-canvas" data-tauri-drag-region />;
}

function drawChevron(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  dir: "up" | "down" | "left" | "right",
  size: number,
  color: string,
  highContrast: boolean
) {
  ctx.strokeStyle = color;
  ctx.lineWidth = highContrast ? 3 : 2.2;
  ctx.lineCap = "round";
  ctx.lineJoin = "round";
  ctx.beginPath();
  const h = size * 0.6;
  switch (dir) {
    case "up":
      ctx.moveTo(x - size, y + h);
      ctx.lineTo(x, y - h);
      ctx.lineTo(x + size, y + h);
      break;
    case "down":
      ctx.moveTo(x - size, y - h);
      ctx.lineTo(x, y + h);
      ctx.lineTo(x + size, y - h);
      break;
    case "left":
      ctx.moveTo(x + h, y - size);
      ctx.lineTo(x - h, y);
      ctx.lineTo(x + h, y + size);
      break;
    case "right":
      ctx.moveTo(x - h, y - size);
      ctx.lineTo(x + h, y);
      ctx.lineTo(x - h, y + size);
      break;
  }
  ctx.stroke();
}

function hexWithAlpha(hex: string, alpha: number): string {
  const a = Math.max(0, Math.min(1, alpha));
  const r = parseInt(hex.slice(1, 3), 16);
  const g = parseInt(hex.slice(3, 5), 16);
  const b = parseInt(hex.slice(5, 7), 16);
  return `rgba(${r}, ${g}, ${b}, ${a})`;
}
