import { useEffect, useRef } from "react";
import type { RadarState } from "../hooks/useAudioFrames";
import {
  clockBearing,
  paletteFor,
  proximityLabel,
  wedgeDegrees,
  type Settings,
} from "../types";

const FADE_MS = 300;
/** Fall duration of a circle from rim to center in "circles" mode. */
const DROP_MS = 700;

interface Props {
  state: React.MutableRefObject<RadarState>;
  settings: Settings;
  noAudio: boolean;
  notReceiving: boolean;
}

/** Compass degrees (0 = N, clockwise) -> canvas radians. */
function toCanvasAngle(deg: number): number {
  return ((deg - 90) * Math.PI) / 180;
}

export default function Radar({ state, settings, noAudio, notReceiving }: Props) {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const settingsRef = useRef(settings);
  settingsRef.current = settings;
  const flagsRef = useRef({ noAudio, notReceiving });
  flagsRef.current = { noAudio, notReceiving };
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
      const colors = paletteFor(s);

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
      const rs = state.current;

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

      // --- stereo: the rear half is unknowable, not merely empty ---
      if (!rs.surround) {
        ctx.save();
        ctx.beginPath();
        ctx.moveTo(cx - R, cy);
        ctx.arc(cx, cy, R, 0, Math.PI);
        ctx.closePath();
        ctx.fillStyle = dark ? "rgba(0, 0, 0, 0.32)" : "rgba(90, 100, 90, 0.16)";
        ctx.fill();
        ctx.restore();
      }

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

      // --- clock ring: callouts are made in clock positions, so the radar
      //     should be readable in the same units without mental conversion ---
      if (s.bearingReadout) {
        ctx.save();
        ctx.strokeStyle = grid;
        ctx.fillStyle = dark
          ? `rgba(170, 195, 170, ${hc ? 0.95 : 0.55})`
          : `rgba(50, 68, 50, ${hc ? 0.95 : 0.65})`;
        ctx.textAlign = "center";
        ctx.textBaseline = "middle";
        ctx.font = `600 ${Math.max(7, R * 0.062)}px "Segoe UI", sans-serif`;
        for (let hh = 0; hh < 12; hh++) {
          const a = toCanvasAngle(hh * 30);
          const major = hh % 3 === 0;
          const r0 = R * (major ? 0.9 : 0.94);
          ctx.lineWidth = major ? 1.6 : 1;
          ctx.beginPath();
          ctx.moveTo(cx + Math.cos(a) * r0, cy + Math.sin(a) * r0);
          ctx.lineTo(cx + Math.cos(a) * R, cy + Math.sin(a) * R);
          ctx.stroke();
          if (major) {
            const rl = R * 0.81;
            ctx.fillText(
              String(hh === 0 ? 12 : hh),
              cx + Math.cos(a) * rl,
              cy + Math.sin(a) * rl
            );
          }
        }
        ctx.restore();
      }

      // --- direction chevrons (first-person view, not a compass) ---
      const chevColor = dark
        ? `rgba(190, 215, 190, ${hc ? 1 : 0.7})`
        : `rgba(40, 55, 40, ${hc ? 1 : 0.75})`;
      const lr = R * 0.93;
      const cs = Math.max(5, R * 0.055);
      drawChevron(ctx, cx, cy - lr, "up", cs, colors.alert, hc);
      drawChevron(ctx, cx, cy + lr, "down", cs, chevColor, hc);
      drawChevron(ctx, cx - lr, cy, "left", cs, chevColor, hc);
      drawChevron(ctx, cx + lr, cy, "right", cs, chevColor, hc);

      // --- live wedges ---
      const age = now - rs.updatedAt;
      if (rs.updatedAt !== 0 && age <= FADE_MS) {
        const fade = 1 - age / FADE_MS;
        const half = ((Math.PI / 180) * wedgeDegrees(s.arcWidth)) / 2;
        for (const p of rs.pulses) {
          if (s.displayMode === "circles" && !p.subtle) continue;
          let alpha = Math.min(1, p.strength * (hc ? 1.4 : 1)) * fade;
          if (p.subtle) alpha = Math.min(alpha, 0.75);
          // Transient focus: hold back sustained sources so impact-like events
          // (steps, shots, doors) are the ones that read at a glance.
          if (!p.transient && !p.subtle) alpha *= 1 - s.transientFocus * 0.7;
          if (alpha < 0.02) continue;

          const color = p.subtle ? colors.smart : colors[p.band];
          if (p.angle === null) {
            ctx.beginPath();
            ctx.arc(cx, cy, R * 0.55, 0, Math.PI * 2);
            ctx.strokeStyle = hexWithAlpha(color, alpha * 0.35);
            ctx.lineWidth = R * 0.06;
            ctx.stroke();
            continue;
          }

          const a = toCanvasAngle(p.angle);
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

      // --- falling circles ---
      if (s.displayMode === "circles") {
        for (const d of rs.drops) {
          const t = (now - d.born) / DROP_MS;
          if (t >= 1) continue;
          const a = toCanvasAngle(d.angle);
          const dist = R * (0.95 - 0.78 * t);
          const loud = Math.min(1, d.strength);
          const alpha = loud * (1 - t * t);
          const dotR = R * (0.01 + 0.05 * s.arcWidth) * (0.45 + 0.55 * loud);
          ctx.save();
          ctx.shadowColor = hexWithAlpha(colors[d.band], alpha * 0.8);
          ctx.shadowBlur = hc ? 3 : 7;
          ctx.beginPath();
          ctx.arc(cx + Math.cos(a) * dist, cy + Math.sin(a) * dist, dotR, 0, Math.PI * 2);
          ctx.fillStyle = hexWithAlpha(colors[d.band], alpha);
          ctx.fill();
          ctx.restore();
        }
      }

      // --- contacts: impact events held on screen after the sound decayed ---
      let primary = null as (typeof rs.contacts)[number] | null;
      if (s.contactHoldMs > 0) {
        for (const c of rs.contacts) {
          const held = now - c.lastHit;
          if (held > s.contactHoldMs) continue;
          if (!primary || c.score > primary.score) primary = c;

          const fade = 1 - held / s.contactHoldMs;
          const a = toCanvasAngle(c.angle);
          // Radius carries distance: acoustically near sources sit closer to
          // you, far ones sit out at the rim.
          const rr = s.proximityRings
            ? R * (0.92 - 0.5 * Math.min(1, Math.max(0, c.proximity)))
            : R * 0.88;
          const px = cx + Math.cos(a) * rr;
          const py = cy + Math.sin(a) * rr;
          const color = colors[c.band];
          const alpha = Math.min(1, 0.35 + 0.65 * fade);

          ctx.save();
          // Radial stub so the eye is led outward along the bearing.
          ctx.strokeStyle = hexWithAlpha(color, alpha * 0.5);
          ctx.lineWidth = hc ? 2 : 1.3;
          ctx.beginPath();
          ctx.moveTo(cx + Math.cos(a) * (rr - R * 0.07), cy + Math.sin(a) * (rr - R * 0.07));
          ctx.lineTo(cx + Math.cos(a) * (rr + R * 0.05), cy + Math.sin(a) * (rr + R * 0.05));
          ctx.stroke();

          const dotR = R * 0.02 * (1 + 0.5 * Math.min(1, c.strength));
          ctx.shadowColor = hexWithAlpha(color, alpha);
          ctx.shadowBlur = hc ? 2 : 6;
          ctx.beginPath();
          ctx.arc(px, py, dotR, 0, Math.PI * 2);
          ctx.fillStyle = hexWithAlpha(color, alpha);
          ctx.fill();
          ctx.restore();

          // Repeat count: a source that keeps hitting is someone moving.
          if (c.hits > 1) {
            ctx.save();
            ctx.fillStyle = hexWithAlpha(color, alpha * 0.9);
            ctx.font = `600 ${Math.max(7, R * 0.055)}px "Segoe UI", sans-serif`;
            ctx.textAlign = "center";
            ctx.textBaseline = "middle";
            ctx.fillText(`${c.hits}`, px + R * 0.055, py - R * 0.045);
            ctx.restore();
          }
        }
      }

      // --- priority pointer + bearing readout ---
      if (s.bearingReadout && primary) {
        const a = toCanvasAngle(primary.angle);
        const color = colors[primary.band];
        const held = now - primary.lastHit;
        const fade = Math.max(0.25, 1 - held / Math.max(1, s.contactHoldMs));
        ctx.save();
        ctx.strokeStyle = hexWithAlpha(color, 0.5 * fade);
        ctx.lineWidth = hc ? 2.5 : 1.8;
        ctx.setLineDash([R * 0.03, R * 0.03]);
        ctx.beginPath();
        ctx.moveTo(cx + Math.cos(a) * R * 0.14, cy + Math.sin(a) * R * 0.14);
        ctx.lineTo(cx + Math.cos(a) * R * 0.8, cy + Math.sin(a) * R * 0.8);
        ctx.stroke();
        ctx.restore();

        ctx.save();
        ctx.textAlign = "center";
        ctx.textBaseline = "middle";
        ctx.fillStyle = hexWithAlpha(color, 0.95);
        ctx.font = `700 ${Math.max(11, R * 0.15)}px "Segoe UI", sans-serif`;
        ctx.fillText(clockBearing(primary.angle), cx, cy + R * 0.3);
        ctx.fillStyle = dark ? "rgba(200, 215, 200, 0.72)" : "rgba(40, 55, 40, 0.78)";
        ctx.font = `500 ${Math.max(8, R * 0.068)}px "Segoe UI", sans-serif`;
        const bits = [proximityLabel(primary.proximity)];
        if (primary.hits > 1) bits.push(`×${primary.hits}`);
        if (!rs.surround) bits.push("front only");
        ctx.fillText(bits.join(" · "), cx, cy + R * 0.44);
        ctx.restore();
      }

      // --- rear alert ---
      if (s.rearAlert) {
        for (const born of rs.rearFlashes) {
          const t = (now - born) / 180;
          if (t >= 1) continue;
          ctx.beginPath();
          ctx.arc(cx, cy, R * (0.08 + 0.92 * t), 0, Math.PI * 2);
          ctx.strokeStyle = hexWithAlpha(colors.alert, (1 - t) * 0.95);
          ctx.lineWidth = 2 + (1 - t) * 6;
          ctx.stroke();
        }
      }

      // --- voice/comms center glow ---
      centerGlow.current += (rs.center - centerGlow.current) * 0.25;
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

      // --- center dot ---
      const level = Math.min(1, rs.overall);
      ctx.beginPath();
      ctx.arc(cx, cy, 3 + level * 4, 0, Math.PI * 2);
      ctx.fillStyle = dark
        ? `rgba(190, 220, 190, ${0.5 + level * 0.4})`
        : `rgba(40, 60, 40, ${0.6 + level * 0.4})`;
      ctx.fill();

      // --- capture diagnostic ---
      const flags = flagsRef.current;
      if (flags.noAudio || flags.notReceiving) {
        const msg = flags.notReceiving ? "NO CAPTURE" : "NO AUDIO";
        const sub = flags.notReceiving ? "check audio device" : "system is silent";
        ctx.save();
        ctx.textAlign = "center";
        ctx.textBaseline = "middle";
        ctx.fillStyle = hexWithAlpha(colors.alert, 0.55 + 0.25 * Math.sin(now / 400));
        ctx.font = `700 ${Math.max(11, R * 0.13)}px "Segoe UI", sans-serif`;
        ctx.fillText(msg, cx, cy - R * 0.3);
        ctx.fillStyle = dark ? "rgba(200, 215, 200, 0.75)" : "rgba(40, 55, 40, 0.8)";
        ctx.font = `500 ${Math.max(9, R * 0.075)}px "Segoe UI", sans-serif`;
        ctx.fillText(sub, cx, cy - R * 0.13);
        ctx.restore();
      }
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
  const h = hex.replace("#", "");
  const full =
    h.length === 3
      ? h
          .split("")
          .map((c) => c + c)
          .join("")
      : h;
  const r = parseInt(full.slice(0, 2), 16) || 0;
  const g = parseInt(full.slice(2, 4), 16) || 0;
  const b = parseInt(full.slice(4, 6), 16) || 0;
  return `rgba(${r}, ${g}, ${b}, ${a})`;
}
