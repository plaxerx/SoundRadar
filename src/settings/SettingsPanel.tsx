import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { Settings } from "../types";

interface Props {
  settings: Settings;
  onChange: (s: Settings) => void;
  onClose: () => void;
}

const HELP: [string, string][] = [
  [
    "Sensitivity boost",
    "Input gain to offset a low Windows volume slider. 0% = calibrated for full volume; if you play at 10–20 volume, try 60–80%.",
  ],
  [
    "Faint boost (green)",
    "Strengthens the green channel: sustained, faint, directional sounds (ambience-adjacent). Higher = more sounds qualify as green and they hold longer.",
  ],
  [
    "Low/Mid/High gain",
    "Per-band weight. Low = rumble/vehicles (orange), Mid = footstep body/voices (yellow), High = cracks/reloads (blue).",
  ],
  [
    "Ambient filter",
    "Suppresses diffuse sound that comes from many directions at once (wind, rain, music bleed). Localized sounds survive.",
  ],
  [
    "Self filter",
    "Attenuates your own gunshots/footsteps: sounds that are dead ahead AND near-max loudness.",
  ],
  [
    "Rear emphasis",
    "Pushes rear surround channels further behind you on the display so rear cues read as rear.",
  ],
  ["Wedge width", "Maximum wedge angle (capped at 5°). Lower = thinner needles."],
  [
    "Voice chat to center",
    "Mono/symmetric audio (Discord voice, centered music) lights the center dot instead of painting wedges.",
  ],
  ["Rear alert", "Red center-to-rim flash when a FAINT new sound appears behind you. Loud rear sounds don't flash."],
  [
    "Falling circles mode",
    "Distinct sounds (gunshots, drum hits, footsteps) drop as circles from the rim toward you, like a falling-key piano. Circle opacity = intensity. Green ambient layer stays as translucent wedges.",
  ],
  ["Session logging", "Writes per-frame pulse data (JSONL) to the config folder for offline tuning."],
  ["Band chips (bottom of radar)", "Click a colored dot to mute/unmute that band."],
  ["Hotkeys", "Ctrl+Alt+S toggles click-through. Ctrl+Alt+1/2/3 loads presets."],
];

export default function SettingsPanel({ settings, onChange, onClose }: Props) {
  const [devices, setDevices] = useState<string[]>([]);
  const [showHelp, setShowHelp] = useState(false);

  useEffect(() => {
    invoke<string[]>("list_audio_devices")
      .then(setDevices)
      .catch(() => setDevices([]));
  }, []);

  const set = <K extends keyof Settings>(key: K, value: Settings[K]) =>
    onChange({ ...settings, [key]: value });

  return (
    <div className="settings-panel">
      <div className="settings-header">
        <span>SETTINGS</span>
        <span>
          <button
            className="icon-btn"
            onClick={() => setShowHelp((v) => !v)}
            aria-label="What do these sliders do?"
          >
            ?
          </button>{" "}
          <button className="icon-btn" onClick={onClose} aria-label="Close settings">
            ✕
          </button>
        </span>
      </div>

      {showHelp && (
        <div className="help-panel">
          {HELP.map(([term, desc]) => (
            <p key={term}>
              <b>{term}</b> — {desc}
            </p>
          ))}
        </div>
      )}

      <label className="field">
        <span>Audio device</span>
        <select
          value={settings.device ?? ""}
          onChange={(e) => set("device", e.target.value === "" ? null : e.target.value)}
        >
          <option value="">Auto (default output)</option>
          {devices.map((d) => (
            <option key={d} value={d}>
              {d}
            </option>
          ))}
        </select>
      </label>

      <label className="field">
        <span>Sensitivity boost — {Math.round(settings.sensitivity * 100)}%</span>
        <input
          type="range"
          min={0}
          max={1}
          step={0.01}
          value={settings.sensitivity}
          onChange={(e) => set("sensitivity", Number(e.target.value))}
        />
      </label>

      <label className="field">
        <span>Faint boost (green) — {Math.round(settings.faintBoost * 100)}%</span>
        <input
          type="range"
          min={0}
          max={1}
          step={0.05}
          value={settings.faintBoost}
          onChange={(e) => set("faintBoost", Number(e.target.value))}
        />
      </label>

      <label className="field">
        <span>Low band gain (footsteps, vehicles) — {Math.round(settings.lowGain * 100)}%</span>
        <input
          type="range"
          min={0.5}
          max={3}
          step={0.1}
          value={settings.lowGain}
          onChange={(e) => set("lowGain", Number(e.target.value))}
        />
      </label>

      <label className="field">
        <span>Mid band gain — {Math.round(settings.midGain * 100)}%</span>
        <input
          type="range"
          min={0.5}
          max={3}
          step={0.1}
          value={settings.midGain}
          onChange={(e) => set("midGain", Number(e.target.value))}
        />
      </label>

      <label className="field">
        <span>High band gain — {Math.round(settings.highGain * 100)}%</span>
        <input
          type="range"
          min={0.5}
          max={3}
          step={0.1}
          value={settings.highGain}
          onChange={(e) => set("highGain", Number(e.target.value))}
        />
      </label>

      <label className="toggle">
        <input
          type="checkbox"
          checked={settings.commsFilter}
          onChange={(e) => set("commsFilter", e.target.checked)}
        />
        <span>Voice chat to center glow (Discord etc.)</span>
      </label>

      <label className="toggle">
        <input
          type="checkbox"
          checked={settings.rearAlert}
          onChange={(e) => set("rearAlert", e.target.checked)}
        />
        <span>Rear alert flash — faint rear sounds (premium)</span>
      </label>

      <label className="toggle">
        <input
          type="checkbox"
          checked={settings.displayMode === "circles"}
          onChange={(e) => set("displayMode", e.target.checked ? "circles" : "wedges")}
        />
        <span>Falling circles mode (instead of directional bars)</span>
      </label>

      <label className="toggle">
        <input
          type="checkbox"
          checked={settings.sessionLog}
          onChange={(e) => set("sessionLog", e.target.checked)}
        />
        <span>Session logging (JSONL for tuning)</span>
      </label>

      <div className="field">
        <span>Presets — load with Ctrl+Alt+1/2/3</span>
        <div className="preset-row">
          {[1, 2, 3].map((n) => (
            <button
              key={n}
              className="preset-btn"
              onClick={() => invoke("load_preset", { slot: n - 1 }).catch(console.error)}
            >
              Load {n}
            </button>
          ))}
        </div>
        <div className="preset-row">
          {[1, 2, 3].map((n) => (
            <button
              key={n}
              className="preset-btn"
              onClick={() => invoke("save_preset", { slot: n - 1 }).catch(console.error)}
            >
              Save {n}
            </button>
          ))}
        </div>
      </div>

      <label className="field">
        <span>Ambient filter — {Math.round(settings.ambientFilter * 100)}%</span>
        <input
          type="range"
          min={0}
          max={1}
          step={0.05}
          value={settings.ambientFilter}
          onChange={(e) => set("ambientFilter", Number(e.target.value))}
        />
      </label>

      <label className="field">
        <span>Self filter (own shots/steps) — {Math.round(settings.selfFilter * 100)}%</span>
        <input
          type="range"
          min={0}
          max={1}
          step={0.05}
          value={settings.selfFilter}
          onChange={(e) => set("selfFilter", Number(e.target.value))}
        />
      </label>

      <label className="field">
        <span>Wedge width — {Math.round(settings.arcWidth * 100)}%</span>
        <input
          type="range"
          min={0.3}
          max={1.5}
          step={0.05}
          value={settings.arcWidth}
          onChange={(e) => set("arcWidth", Number(e.target.value))}
        />
      </label>

      <label className="field">
        <span>Rear emphasis — {Math.round(settings.rearBias * 100)}%</span>
        <input
          type="range"
          min={0}
          max={1}
          step={0.05}
          value={settings.rearBias}
          onChange={(e) => set("rearBias", Number(e.target.value))}
        />
      </label>

      <label className="field">
        <span>Radar size — {settings.radarSize}px</span>
        <input
          type="range"
          min={240}
          max={640}
          step={10}
          value={settings.radarSize}
          onChange={(e) => set("radarSize", Number(e.target.value))}
        />
      </label>

      <label className="field">
        <span>Opacity — {Math.round(settings.opacity * 100)}%</span>
        <input
          type="range"
          min={0.2}
          max={1}
          step={0.05}
          value={settings.opacity}
          onChange={(e) => set("opacity", Number(e.target.value))}
        />
      </label>

      <label className="field">
        <span>UI scale — {Math.round(settings.uiScale * 100)}%</span>
        <input
          type="range"
          min={0.75}
          max={1.5}
          step={0.05}
          value={settings.uiScale}
          onChange={(e) => set("uiScale", Number(e.target.value))}
        />
      </label>

      <label className="toggle">
        <input
          type="checkbox"
          checked={settings.alwaysOnTop}
          onChange={(e) => set("alwaysOnTop", e.target.checked)}
        />
        <span>Always on top</span>
      </label>

      <label className="toggle">
        <input
          type="checkbox"
          checked={settings.clickThrough}
          onChange={(e) => set("clickThrough", e.target.checked)}
        />
        <span>Click-through (Ctrl+Alt+S to toggle back)</span>
      </label>

      <label className="toggle">
        <input
          type="checkbox"
          checked={settings.highContrast}
          onChange={(e) => set("highContrast", e.target.checked)}
        />
        <span>High contrast</span>
      </label>

      <label className="toggle">
        <input
          type="checkbox"
          checked={settings.palette === "colorblind"}
          onChange={(e) => set("palette", e.target.checked ? "colorblind" : "default")}
        />
        <span>Color-blind friendly palette</span>
      </label>

      <label className="toggle">
        <input
          type="checkbox"
          checked={settings.theme === "light"}
          onChange={(e) => set("theme", e.target.checked ? "light" : "dark")}
        />
        <span>Light theme</span>
      </label>

      <p className="disclaimer">
        SoundScout is an accessibility tool for deaf and hard-of-hearing
        players. It visualizes your system's audio output only and is not
        intended to provide a competitive advantage. Some online games'
        terms of service may prohibit third-party tools; use with such games
        is at your own risk, and SoundScout's authors accept no liability for
        bans, suspensions, or other penalties that may result.
      </p>
    </div>
  );
}
