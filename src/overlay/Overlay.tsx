import { useEffect, useRef } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { BorderRenderer, styles, type CategoryStyle, type RenderParams } from "../render/border";
import type { OverlayGeometry, Profile, Scene, Settings } from "../types";

/**
 * One edge strip of the border. Each strip is its own click-through window;
 * it draws only its own rectangle of the monitor, from the shared geometry.
 */
export default function Overlay({ edge }: { edge: string }) {
  const canvasRef = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    const canvas = canvasRef.current!;
    const renderer = new BorderRenderer(canvas);
    let geometry: OverlayGeometry | null = null;
    let params: RenderParams | null = null;
    let cats: CategoryStyle[] = [];
    let scene: Scene | null = null;
    let dirty = true;
    let raf = 0;

    const applyGeometry = () => {
      if (!geometry) return;
      const rect = geometry.rects[edge];
      if (!rect) return;
      // Window size is physical pixels; draw at that resolution.
      canvas.width = rect.w;
      canvas.height = rect.h;
      // ~2–3 physical px per texel keeps the strip cheap and the glow smooth.
      const texel = Math.max(2, Math.round(Math.max(geometry.monitorWidth, geometry.monitorHeight) / 1400));
      renderer.setGeometry(
        geometry.monitorWidth,
        geometry.monitorHeight,
        geometry.depth,
        geometry.edges,
        rect,
        texel,
      );
      dirty = true;
    };
    const applySettings = (s: Settings) => {
      params = {
        intensity: s.intensity,
        spreadDeg: s.spreadDeg,
        softness: s.softness,
        dynamicDepth: s.dynamicDepth,
        idleGlow: s.idleGlow,
        sustainedGain: s.sustainedLayer ? s.sustainedGain : 0,
      };
      dirty = true;
    };

    const frame = () => {
      raf = requestAnimationFrame(frame);
      if (!dirty || !params) return;
      dirty = false;
      renderer.render(scene, cats, params);
    };
    raf = requestAnimationFrame(frame);

    const unlisten: Array<Promise<() => void>> = [
      listen<Scene>("scene", (e) => {
        scene = e.payload;
        dirty = true;
      }),
      listen<Settings>("settings-changed", (e) => applySettings(e.payload)),
      listen<Profile>("profile-changed", (e) => {
        cats = styles(e.payload.categories);
        dirty = true;
      }),
      listen<OverlayGeometry>("overlay-geometry", (e) => {
        geometry = e.payload;
        applyGeometry();
      }),
    ];

    Promise.all([
      invoke<Settings>("get_settings"),
      invoke<Profile>("get_profile"),
      invoke<OverlayGeometry | null>("overlay_geometry"),
    ]).then(([s, p, g]) => {
      applySettings(s);
      cats = styles(p.categories);
      geometry = g;
      applyGeometry();
    });

    return () => {
      cancelAnimationFrame(raf);
      unlisten.forEach((u) => u.then((f) => f()));
    };
  }, [edge]);

  return <canvas ref={canvasRef} className="overlay-canvas" />;
}
