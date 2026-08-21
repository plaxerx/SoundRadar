import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import Radar from "./radar/Radar";
import SettingsPanel from "./settings/SettingsPanel";
import { useAudioFrames } from "./hooks/useAudioFrames";
import { DEFAULT_SETTINGS, paletteFor, type Band, type Settings } from "./types";
import "./App.css";

const BAND_MUTE_KEY = {
  low: "lowMuted",
  mid: "midMuted",
  high: "highMuted",
} as const;

/** Silence longer than this raises the on-radar capture warning. */
const NO_AUDIO_MS = 3000;

export default function App() {
  const { state: radarState, status } = useAudioFrames();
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

  // Settings the backend already applied and persisted (presets, reset).
  const replaceSettings = useCallback((s: Settings) => setSettings(s), []);

  const colors = paletteFor(settings);
  const noAudio = status.receiving && status.silentMs > NO_AUDIO_MS;

  return (
    <div
      className={`app theme-${settings.theme}`}
      style={{ fontSize: `${settings.uiScale}em` }}
      data-tauri-drag-region
    >
      {/* Opacity applies to the radar only — the settings panel stays legible
          even when the overlay is dialled down to 20%. */}
      <div className="radar-layer" style={{ opacity: settings.opacity }}>
        <Radar
          state={radarState}
          settings={settings}
          noAudio={noAudio}
          notReceiving={!status.receiving}
        />
      </div>

      {settings.sessionLog && (
        <div className="rec-badge" aria-label="Session recording in progress">
          <span className="rec-dot" />
          REC
        </div>
      )}

      {/* Click-through hides the gear, so without this the only way back is a
          hotkey you have to already know — which is how you get locked out of
          your own settings. The way out is always on screen now. */}
      {settings.clickThrough && (
        <div className="ct-badge">CLICK-THROUGH · CTRL+ALT+S</div>
      )}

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
              style={{ background: colors[b] }}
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
          status={status}
          onChange={applySettings}
          onReplace={replaceSettings}
          onClose={() => setShowSettings(false)}
        />
      )}
    </div>
  );
}
