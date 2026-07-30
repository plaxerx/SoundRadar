import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import Radar from "./radar/Radar";
import SettingsPanel from "./settings/SettingsPanel";
import { useAudioFrames } from "./hooks/useAudioFrames";
import { DEFAULT_SETTINGS, PALETTES, type Band, type Settings } from "./types";

const BAND_MUTE_KEY = {
  low: "lowMuted",
  mid: "midMuted",
  high: "highMuted",
} as const;
import "./App.css";

export default function App() {
  const radarState = useAudioFrames();
  const [settings, setSettings] = useState<Settings>(DEFAULT_SETTINGS);
  const [showSettings, setShowSettings] = useState(false);
  const loaded = useRef(false);

  // Load persisted settings once at startup.
  useEffect(() => {
    invoke<Settings>("get_settings")
      .then((s) => {
        setSettings(s);
        loaded.current = true;
      })
      .catch(() => {
        loaded.current = true;
      });
  }, []);

  // The backend toggles click-through on Ctrl+Alt+S; keep the UI in sync.
  useEffect(() => {
    const unlisten = listen<boolean>("click-through-changed", (e) => {
      setSettings((s) => ({ ...s, clickThrough: e.payload }));
    });
    return () => {
      unlisten.then((f) => f());
    };
  }, []);

  // Preset loads (buttons or Ctrl+Alt+1/2/3) are applied backend-side and
  // broadcast back; just mirror them in the UI.
  useEffect(() => {
    const unlisten = listen<Settings>("settings-changed", (e) => {
      setSettings(e.payload);
    });
    return () => {
      unlisten.then((f) => f());
    };
  }, []);

  const applySettings = useCallback((s: Settings) => {
    setSettings(s);
    if (loaded.current) {
      invoke("set_settings", { settings: s }).catch(console.error);
    }
  }, []);

  return (
    <div
      className={`app theme-${settings.theme}`}
      style={{ opacity: settings.opacity, fontSize: `${settings.uiScale}em` }}
      data-tauri-drag-region
    >
      <Radar state={radarState} settings={settings} />

      {!settings.clickThrough && (
        <button
          className="icon-btn gear"
          aria-label="Open settings"
          onClick={() => setShowSettings((v) => !v)}
        >
          ⚙
        </button>
      )}

      {!settings.clickThrough && !showSettings && (
        <div className="band-chips">
          {(["low", "mid", "high"] as Band[]).map((b) => (
            <button
              key={b}
              className={`chip ${settings[BAND_MUTE_KEY[b]] ? "chip-muted" : ""}`}
              style={{ background: PALETTES[settings.palette][b] }}
              aria-label={`Toggle ${b} band`}
              title={`${b} band ${settings[BAND_MUTE_KEY[b]] ? "muted" : "on"}`}
              onClick={() =>
                applySettings({
                  ...settings,
                  [BAND_MUTE_KEY[b]]: !settings[BAND_MUTE_KEY[b]],
                })
              }
            />
          ))}
        </div>
      )}

      {showSettings && (
        <SettingsPanel
          settings={settings}
          onChange={applySettings}
          onClose={() => setShowSettings(false)}
        />
      )}
    </div>
  );
}
