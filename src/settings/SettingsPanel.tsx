import { useEffect, useState } from "react";
import { getVersion } from "@tauri-apps/api/app";
import { invoke } from "@tauri-apps/api/core";
import { Section, Slider, Toggle } from "./Controls";
import type { AudioStatus } from "../hooks/useAudioFrames";
import { wedgeDegrees, type Settings } from "../types";

interface Props {
  settings: Settings;
  status: AudioStatus;
  onChange: (s: Settings) => void;
  onReplace: (s: Settings) => void;
  onClose: () => void;
}

type SectionName =
  | "detect"
  | "contacts"
  | "display"
  | "window"
  | "presets"
  | "advanced";

export default function SettingsPanel({
  settings,
  status,
  onChange,
  onReplace,
  onClose,
}: Props) {
  const [devices, setDevices] = useState<string[]>([]);
  const [presets, setPresets] = useState<(string | null)[]>([null, null, null]);
  const [presetName, setPresetName] = useState("");
  const [toast, setToast] = useState<string | null>(null);
  const [version, setVersion] = useState("");
  const [open, setOpen] = useState<Set<SectionName>>(
    () => new Set<SectionName>(["detect", "contacts"])
  );

  useEffect(() => {
    getVersion().then(setVersion).catch(() => {});
  }, []);

  const refreshPresets = () =>
    invoke<(string | null)[]>("list_presets")
      .then(setPresets)
      .catch(() => setPresets([null, null, null]));

  useEffect(() => {
    invoke<string[]>("list_audio_devices")
      .then(setDevices)
      .catch(() => setDevices([]));
    refreshPresets();
  }, []);

  useEffect(() => {
    if (!toast) return;
    const id = window.setTimeout(() => setToast(null), 2200);
    return () => window.clearTimeout(id);
  }, [toast]);

  const set = <K extends keyof Settings>(key: K, value: Settings[K]) =>
    onChange({ ...settings, [key]: value });

  const toggleSection = (name: SectionName) =>
    setOpen((cur) => {
      const next = new Set(cur);
      if (!next.delete(name)) next.add(name);
      return next;
    });

  const ALL_SECTIONS: SectionName[] = [
    "detect",
    "contacts",
    "display",
    "window",
    "presets",
    "advanced",
  ];
  const allOpen = ALL_SECTIONS.every((n) => open.has(n));
  const toggleAll = () =>
    setOpen(allOpen ? new Set<SectionName>() : new Set(ALL_SECTIONS));

  const savePreset = (slot: number) =>
    invoke("save_preset", { slot, name: presetName })
      .then(() => {
        setPresetName("");
        refreshPresets();
        setToast(`Saved to slot ${slot + 1}`);
      })
      .catch((e) => setToast(String(e)));

  const loadPreset = (slot: number) =>
    invoke<Settings>("load_preset", { slot })
      .then((s) => {
        onReplace(s);
        setToast(`Loaded ${presets[slot] ?? `slot ${slot + 1}`}`);
      })
      .catch((e) => setToast(String(e)));

  const resetAll = () =>
    invoke<Settings>("reset_settings")
      .then((s) => {
        onReplace(s);
        setToast("Tuning reset to defaults");
      })
      .catch((e) => setToast(String(e)));

  // --- capture status line ---
  const silent = status.silentMs > 3000;
  const chLabel = !status.receiving
    ? "no capture"
    : status.channels === 0
      ? "starting…"
      : status.surround
        ? `${status.channels}.0 surround`
        : status.channels === 2
          ? "stereo"
          : `${status.channels} ch`;
  const rateLabel = status.sampleRate ? `${(status.sampleRate / 1000).toFixed(1)} kHz` : "—";
  const statusClass = !status.receiving ? "bad" : silent ? "warn" : "good";

  return (
    <div className="settings-panel">
      <div className="settings-header">
        <span>SETTINGS</span>
        <span className="header-actions">
          <button
            className="icon-btn"
            onClick={toggleAll}
            aria-label={allOpen ? "Collapse all sections" : "Expand all sections"}
            title={allOpen ? "Collapse all" : "Expand all"}
          >
            {allOpen ? "▴▴" : "▾▾"}
          </button>
          <button className="icon-btn" onClick={onClose} aria-label="Close settings">
            ✕
          </button>
        </span>
      </div>

      {/* Always visible: proves whether audio is actually reaching the app. */}
      <div className={`status-card status-${statusClass}`}>
        <div className="status-row">
          <span className="status-dot" />
          <b>
            {!status.receiving
              ? "No capture"
              : silent
                ? "Silent"
                : "Receiving audio"}
          </b>
          <span className="status-meta">
            {chLabel} · {rateLabel}
          </span>
        </div>
        <div className="meter" title={`${status.inputDb.toFixed(1)} dBFS`}>
          <div className="meter-fill" style={{ width: `${status.inputLevel * 100}%` }} />
        </div>
        <div className="band-meters">
          {(["low", "mid", "high"] as const).map((b, i) => (
            <div key={b} className={`band-meter band-${b}`}>
              <div
                className="band-meter-fill"
                style={{ width: `${Math.min(1, status.bandLevels[i]) * 100}%` }}
              />
            </div>
          ))}
        </div>
        <div className="rec-row">
          <button
            className={`rec-btn ${settings.sessionLog ? "rec-on" : ""}`}
            onClick={() => set("sessionLog", !settings.sessionLog)}
            title="Record this session's detections to a JSONL file for tuning"
          >
            <span className="rec-dot" />
            {settings.sessionLog ? "Recording session" : "Record session"}
          </button>
          <button
            className="preset-btn"
            onClick={() => invoke("open_config_dir")}
            title="Open the folder holding session logs and settings"
          >
            Data folder
          </button>
        </div>
        {settings.sessionLog && (
          <p className="hint">
            Writing every detection to disk (no audio is recorded). Play
            normally, switch this off afterwards, then share the newest{" "}
            <code>session-….jsonl</code> from the Data folder.
          </p>
        )}
        {!status.surround && status.receiving && status.channels === 2 && (
          <p className="hint">
            Stereo output carries no front/back information — the rear half of
            the radar is shaded and rear alerts are unavailable. Set Windows to
            5.1 or 7.1 for rear detection.
          </p>
        )}
      </div>

      <label className="field">
        <div className="field-head">
          <span>Audio device</span>
        </div>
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

      <Section title="Detection" open={open.has("detect")} onToggle={() => toggleSection("detect")}>
        <Slider
          label="Sensitivity"
          value={settings.sensitivity}
          min={0}
          max={1}
          step={0.01}
          percent
          hint="Lowers the detection threshold. Higher = fainter sounds appear (and more clutter)."
          onChange={(v) => set("sensitivity", v)}
        />
        <Slider
          label="Ambient filter"
          value={settings.ambientFilter}
          min={0}
          max={1}
          step={0.05}
          percent
          hint="Suppresses sound spread across many directions at once (wind, rain, music bleed)."
          onChange={(v) => set("ambientFilter", v)}
        />
        <Slider
          label="Self filter"
          value={settings.selfFilter}
          min={0}
          max={1}
          step={0.05}
          percent
          hint="Attenuates your own shots/steps: dead ahead AND near-max loudness. High values can also dim a close frontal enemy."
          onChange={(v) => set("selfFilter", v)}
        />
        <Slider
          label="Green channel width"
          value={settings.faintBoost}
          min={0}
          max={1}
          step={0.05}
          percent
          hint="How readily sustained faint directional sound qualifies as the green ambient layer, and how long it holds."
          onChange={(v) => set("faintBoost", v)}
        />
        <Slider
          label="Low band (rumble, vehicles)"
          value={settings.lowGain}
          min={0.5}
          max={3}
          step={0.1}
          percent
          onChange={(v) => set("lowGain", v)}
        />
        <Slider
          label="Mid band (voices, footstep body)"
          value={settings.midGain}
          min={0.5}
          max={3}
          step={0.1}
          percent
          onChange={(v) => set("midGain", v)}
        />
        <Slider
          label="High band (cracks, reloads)"
          value={settings.highGain}
          min={0.5}
          max={3}
          step={0.1}
          percent
          hint="Band weighting shifts each band's threshold. 300% ≈ 9.5 dB more sensitive."
          onChange={(v) => set("highGain", v)}
        />
      </Section>

      <Section
        title="Contacts &amp; guidance"
        open={open.has("contacts")}
        onToggle={() => toggleSection("contacts")}
      >
        <p className="hint">
          A footstep is over in well under a second. Contacts keep impact-like
          events on the radar afterwards, so you can glance over once something
          has already happened and still be pointed at it.
        </p>
        <Slider
          label="Contact hold"
          value={settings.contactHoldMs}
          min={0}
          max={8000}
          step={250}
          unit="ms"
          hint="How long a contact stays on the radar after its last hit. 0 turns contacts off."
          onChange={(v) => set("contactHoldMs", Math.round(v))}
        />
        <Slider
          label="Transient focus"
          value={settings.transientFocus}
          min={0}
          max={1}
          step={0.05}
          percent
          hint="Dims sustained sources (engines, wind, music) so impacts — steps, shots, doors — carry the display."
          onChange={(v) => set("transientFocus", v)}
        />
        <Toggle
          label="Clock ring and bearing readout"
          checked={settings.bearingReadout}
          hint="Clock numerals on the rim, plus the bearing of the highest-priority contact in callout form."
          onChange={(v) => set("bearingReadout", v)}
        />
        <Toggle
          label="Distance from frequency balance"
          checked={settings.proximityRings}
          hint="Air absorbs high frequencies with distance, so bright events are drawn nearer the centre and low-only rumbles out at the rim. An estimate, not a rangefinder."
          onChange={(v) => set("proximityRings", v)}
        />
      </Section>

      <Section title="Display" open={open.has("display")} onToggle={() => toggleSection("display")}>
        <Toggle
          label="Falling circles (instead of wedges)"
          checked={settings.displayMode === "circles"}
          hint="Distinct sounds drop from the rim toward you, like a falling-key piano."
          onChange={(v) => set("displayMode", v ? "circles" : "wedges")}
        />
        <Slider
          label={`Mark size — ${wedgeDegrees(settings.arcWidth).toFixed(0)}° wedge`}
          value={settings.arcWidth}
          min={0}
          max={1}
          step={0.01}
          percent
          hint="Wedge angle from 1° to 20° (also scales falling circles)."
          onChange={(v) => set("arcWidth", v)}
        />
        <Toggle
          label="High contrast"
          checked={settings.highContrast}
          onChange={(v) => set("highContrast", v)}
        />
        <Toggle
          label="Light theme"
          checked={settings.theme === "light"}
          onChange={(v) => set("theme", v ? "light" : "dark")}
        />
        <div className="field">
          <div className="field-head">
            <label htmlFor="palette">Colour palette</label>
          </div>
          <select
            id="palette"
            value={settings.palette}
            onChange={(e) => set("palette", e.target.value as Settings["palette"])}
          >
            <option value="default">Default</option>
            <option value="colorblind">Colour-blind friendly (Okabe–Ito)</option>
            <option value="custom">Custom</option>
          </select>
        </div>
        {settings.palette === "custom" && (
          <div className="color-row">
            {(
              [
                ["colorLow", "Low"],
                ["colorMid", "Mid"],
                ["colorHigh", "High"],
                ["colorSmart", "Green"],
              ] as const
            ).map(([key, label]) => (
              <label key={key} className="color-pick">
                <input
                  type="color"
                  value={settings[key]}
                  onChange={(e) => set(key, e.target.value)}
                />
                <span>{label}</span>
              </label>
            ))}
          </div>
        )}
      </Section>

      <Section title="Window" open={open.has("window")} onToggle={() => toggleSection("window")}>
        <Slider
          label="Radar size"
          value={settings.radarSize}
          min={240}
          max={640}
          step={10}
          unit="px"
          onChange={(v) => set("radarSize", Math.round(v))}
        />
        <Slider
          label="Opacity"
          value={settings.opacity}
          min={0.2}
          max={1}
          step={0.05}
          percent
          onChange={(v) => set("opacity", v)}
        />
        <Slider
          label="UI scale"
          value={settings.uiScale}
          min={0.75}
          max={1.5}
          step={0.05}
          percent
          onChange={(v) => set("uiScale", v)}
        />
        <Toggle
          label="Always on top"
          checked={settings.alwaysOnTop}
          onChange={(v) => set("alwaysOnTop", v)}
        />
        <Toggle
          label="Click-through"
          checked={settings.clickThrough}
          hint="Mouse passes through the radar. Ctrl+Alt+S toggles it back."
          onChange={(v) => set("clickThrough", v)}
        />
        <Toggle
          label="Start with Windows"
          checked={settings.startWithWindows}
          onChange={(v) => set("startWithWindows", v)}
        />
      </Section>

      <Section title="Presets" open={open.has("presets")} onToggle={() => toggleSection("presets")}>
        <p className="hint">
          Presets store tuning only — your window size, theme and opacity stay
          put. Load any slot with Ctrl+Alt+1/2/3, even mid-game.
        </p>
        <input
          className="text-input"
          type="text"
          placeholder="Name for the next save (e.g. Sneak)"
          value={presetName}
          onChange={(e) => setPresetName(e.target.value)}
        />
        {[0, 1, 2].map((slot) => (
          <div key={slot} className="preset-row">
            <span className="preset-name">
              {slot + 1}. {presets[slot] ?? <i>empty</i>}
            </span>
            <button className="preset-btn" onClick={() => savePreset(slot)}>
              Save
            </button>
            <button
              className="preset-btn"
              disabled={!presets[slot]}
              onClick={() => loadPreset(slot)}
            >
              Load
            </button>
          </div>
        ))}
      </Section>

      <Section
        title="Advanced"
        open={open.has("advanced")}
        onToggle={() => toggleSection("advanced")}
      >
        <Toggle
          label="Route voice chat / music to centre"
          checked={settings.commsFilter}
          hint="Centred, highly-correlated audio (Discord, game music) lights the centre dot instead of painting wedges. Now applied per frequency, so a panned footstep still shows through music."
          onChange={(v) => set("commsFilter", v)}
        />
        <Toggle
          label="Rear alert flash"
          checked={settings.rearAlert}
          disabled={!status.surround}
          hint={
            status.surround
              ? "Flashes when a FAINT new sound appears behind you. Loud rear sounds don't flash."
              : "Requires surround output — stereo cannot resolve front from back."
          }
          onChange={(v) => set("rearAlert", v)}
        />
        <Slider
          label="Rear emphasis"
          value={settings.rearBias}
          min={0}
          max={1}
          step={0.05}
          percent
          disabled={!status.surround}
          hint="Pushes rear surround channels further behind you so rear cues read as rear."
          onChange={(v) => set("rearBias", v)}
        />
        <div className="preset-row">
          <button className="preset-btn danger" onClick={resetAll}>
            Reset tuning
          </button>
        </div>
      </Section>

      {toast && <div className="toast">{toast}</div>}

      <p className="disclaimer">
        SoundScout is an accessibility tool for deaf and hard-of-hearing
        players. It visualizes your system's audio output only and is not
        intended to provide a competitive advantage. Some online games' terms of
        service may prohibit third-party tools; use with such games is at your
        own risk, and SoundScout's authors accept no liability for bans,
        suspensions, or other penalties that may result.
      </p>
      {version && <p className="version">SoundScout v{version}</p>}
    </div>
  );
}
