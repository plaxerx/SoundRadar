import { invoke } from "@tauri-apps/api/core";
import type { AppData } from "./SettingsApp";
import { Card, Slider } from "./Controls";

export default function DetectionPage({ settings: s, update, status }: AppData) {
  return (
    <div className="page">
      <h1>Detection</h1>
      <Card title="What counts as a sound">
        <Slider
          label="Sensitivity"
          value={s.sensitivity}
          min={0}
          max={1}
          step={0.01}
          percent
          hint="Higher shows fainter and more distant sounds, and more clutter. It moves the detection thresholds; it does not amplify anything."
          onChange={(v) => update({ sensitivity: v })}
        />
        <Slider
          label="Hide my own sounds"
          value={s.hideOwn}
          min={0}
          max={1}
          step={0.01}
          percent
          hint="Your own gun and footsteps are loud and either centred or spread over every speaker. Higher hides quieter centred sounds too, which can hide an enemy directly ahead. 0 = off."
          onChange={(v) => update({ hideOwn: v })}
        />
        <Slider
          label="Classification window"
          value={s.classifyMs}
          min={20}
          max={200}
          step={10}
          unit="ms"
          hint="A sound lights immediately with a first guess at its type, then its colour is confirmed after this much audio. Longer is more accurate for weapon signatures."
          onChange={(v) => update({ classifyMs: Math.round(v) })}
        />
      </Card>
      <Card title="Recording for tuning">
        <p className="hint">
          Record audio writes exactly what SoundScout hears (every channel) to a WAV file in the data folder's
          <code> recordings</code> folder, up to 10 minutes. Run it through the replay tool to tune rules offline;
          see the README.
        </p>
        {status?.recording && (
          <div className="banner ok">
            <span className="rec-dot" /> Recording to {status.recording}
          </div>
        )}
        <div className="row">
          <button className="btn" disabled={!!status?.recording} onClick={() => invoke("record_start")}>
            Record audio
          </button>
          <button className="btn ghost" onClick={() => invoke("record_stop")}>
            Stop
          </button>
          <button className="btn ghost" onClick={() => invoke("open_config_dir")}>
            Open data folder
          </button>
        </div>
      </Card>
      <div className="row">
        <button
          className="btn ghost small"
          onClick={() => invoke("reset_settings")}
          title="Resets look and tuning; keeps devices, monitor and profile"
        >
          Reset border & detection settings
        </button>
      </div>
    </div>
  );
}
