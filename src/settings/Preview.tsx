import { useEffect, useRef } from "react";
import { listen } from "@tauri-apps/api/event";
import { BorderRenderer, styles } from "../render/border";
import type { Category, Scene, Settings } from "../types";

interface Props {
  settings: Settings;
  categories: Category[];
  monitorWidth: number;
  monitorHeight: number;
}

/**
 * A miniature of the chosen monitor with the live border, drawn by the same
 * renderer as the real edge windows.
 */
export default function Preview({ settings, categories, monitorWidth, monitorHeight }: Props) {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const live = useRef({ settings, categories });
  live.current = { settings, categories };
  const rendererRef = useRef<BorderRenderer | null>(null);
  const sceneRef = useRef<Scene | null>(null);
  const dirtyRef = useRef(true);

  const W = 520;
  const H = Math.round((W * monitorHeight) / Math.max(1, monitorWidth));

  // Geometry: the whole monitor in a W×H canvas. The border is drawn at true
  // scale, but never thinner than 5 preview pixels so it stays visible.
  useEffect(() => {
    const canvas = canvasRef.current!;
    const dpr = window.devicePixelRatio || 1;
    canvas.width = Math.round(W * dpr);
    canvas.height = Math.round(H * dpr);
    if (!rendererRef.current) rendererRef.current = new BorderRenderer(canvas);
    const scale = monitorWidth / W;
    const depth = Math.max(settings.depthPx, 5 * scale);
    rendererRef.current.setGeometry(
      monitorWidth,
      monitorHeight,
      depth,
      [settings.edgeTop, settings.edgeBottom, settings.edgeLeft, settings.edgeRight],
      { x: 0, y: 0, w: monitorWidth, h: monitorHeight },
      scale / dpr,
    );
    dirtyRef.current = true;
  }, [
    W,
    H,
    monitorWidth,
    monitorHeight,
    settings.depthPx,
    settings.edgeTop,
    settings.edgeBottom,
    settings.edgeLeft,
    settings.edgeRight,
  ]);

  useEffect(() => {
    dirtyRef.current = true;
  }, [settings, categories]);

  useEffect(() => {
    let raf = 0;
    const frame = () => {
      raf = requestAnimationFrame(frame);
      const r = rendererRef.current;
      if (!r || !dirtyRef.current) return;
      dirtyRef.current = false;
      const { settings: s, categories: c } = live.current;
      r.render(sceneRef.current, styles(c), {
        intensity: s.intensity,
        spreadDeg: s.spreadDeg,
        softness: s.softness,
        dynamicDepth: s.dynamicDepth,
        idleGlow: Math.max(s.idleGlow, 0),
        sustainedGain: s.sustainedLayer ? s.sustainedGain : 0,
      });
    };
    raf = requestAnimationFrame(frame);
    const un = listen<Scene>("scene", (e) => {
      sceneRef.current = e.payload;
      dirtyRef.current = true;
    });
    return () => {
      cancelAnimationFrame(raf);
      un.then((f) => f());
    };
  }, []);

  return (
    <div className="preview" style={{ width: W, height: H }}>
      <div className="preview-screen" />
      <canvas ref={canvasRef} style={{ width: W, height: H }} />
      <span className="preview-label preview-front">ahead</span>
      <span className="preview-label preview-back">behind</span>
      <span className="preview-label preview-left">left</span>
      <span className="preview-label preview-right">right</span>
    </div>
  );
}
