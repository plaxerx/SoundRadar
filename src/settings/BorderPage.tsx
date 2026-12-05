import { invoke } from "@tauri-apps/api/core";
import type { AppData } from "./SettingsApp";
import { Card, Select, Slider, Toggle } from "./Controls";
import Preview from "./Preview";

const PRIMARY = "__primary__";

export default function BorderPage({ settings: s, update, monitors, profile, refreshDevices }: AppData) {
  const mon =
    monitors.find((m) => m.id === s.monitor) ?? monitors.find((m) => m.primary) ?? monitors[0] ?? null;
  const monW = mon?.width ?? 1920;
  const monH = mon?.height ?? 1080;

  return (
    <div className="page">
      <h1>Border</h1>
      <p className="lede">
        Sounds light up the edge of the screen in the direction they come from: the top edge is ahead, the sides
        are left and right, the bottom edge is behind you. Colour shows the kind of sound.
      </p>

      <Card
        title="Preview"
        actions={
          <button className="btn ghost small" onClick={() => invoke("test_pattern", { seconds: 6 })}>
            Test pattern
          </button>
        }
      >
        <div className="preview-wrap">
          <Preview settings={s} categories={profile.categories} monitorWidth={monW} monitorHeight={monH} />
        </div>
      </Card>

      <Card title="Placement">
        <Toggle
          label="Show the border"
          checked={s.overlayEnabled}
          onChange={(v) => update({ overlayEnabled: v })}
        />
        <Select
          label="Monitor"
          value={s.monitor ?? PRIMARY}
          options={[
            { value: PRIMARY, label: "Primary monitor" },
            ...monitors.map((m) => ({ value: m.id, label: m.label })),
          ]}
          hint="The monitor the game runs on. This settings window can live on any other monitor."
          onChange={(v) => update({ monitor: v === PRIMARY ? null : v })}
        />
        <div className="row">
          <button className="btn ghost small" onClick={refreshDevices}>
            Refresh monitors
          </button>
        </div>
        <div className="edge-toggles">
          <span className="field-label-text">Edges</span>
          <Toggle label="Top" checked={s.edgeTop} onChange={(v) => update({ edgeTop: v })} />
          <Toggle label="Bottom" checked={s.edgeBottom} onChange={(v) => update({ edgeBottom: v })} />
          <Toggle label="Left" checked={s.edgeLeft} onChange={(v) => update({ edgeLeft: v })} />
          <Toggle label="Right" checked={s.edgeRight} onChange={(v) => update({ edgeRight: v })} />
        </div>
        {!s.edgeBottom && <p className="hint">With the bottom edge off, sounds directly behind you only show as spill on the lower corners.</p>}
        <Slider
          label="Border depth"
          value={s.depthPx}
          min={4}
          max={Math.max(40, Math.floor(Math.min(monW, monH) / 3))}
          step={1}
          unit="px"
          hint="How far the light reaches into the screen, in screen pixels."
          onChange={(v) => update({ depthPx: Math.round(v) })}
        />
      </Card>

      <Card title="Light">
        <Slider
          label="Intensity"
          value={s.intensity}
          min={0.05}
          max={1}
          step={0.01}
          percent
          onChange={(v) => update({ intensity: v })}
        />
        <Slider
          label="Spread"
          value={s.spreadDeg}
          min={6}
          max={120}
          step={1}
          unit="°"
          hint="How wide one sound's light is along the border, in degrees of direction. Narrow is more precise; wide is easier to catch from the corner of your eye."
          onChange={(v) => update({ spreadDeg: v })}
        />
        <Slider
          label="Softness"
          value={s.softness}
          min={0}
          max={1}
          step={0.01}
          percent
          hint="0 is a solid band; higher fades gradually into the screen."
          onChange={(v) => update({ softness: v })}
        />
        <Toggle
          label="Louder sounds reach deeper"
          checked={s.dynamicDepth}
          onChange={(v) => update({ dynamicDepth: v })}
        />
        <Slider
          label="Idle outline"
          value={s.idleGlow}
          min={0}
          max={0.3}
          step={0.01}
          percent
          hint="A faint always-on outline, handy while positioning. 0 = invisible when quiet."
          onChange={(v) => update({ idleGlow: v })}
        />
      </Card>

      <Card title="Timing">
        <Slider
          label="Hold"
          value={s.holdMs}
          min={0}
          max={3000}
          step={10}
          unit="ms"
          hint="How long a sound stays at full light after it is heard. A footstep lasts a fraction of a second; holding it makes it catchable."
          onChange={(v) => update({ holdMs: Math.round(v) })}
        />
        <Slider
          label="Fade"
          value={s.fadeMs}
          min={50}
          max={5000}
          step={10}
          unit="ms"
          onChange={(v) => update({ fadeMs: Math.round(v) })}
        />
        <Slider
          label="Show at most"
          value={s.maxSources}
          min={0}
          max={8}
          step={1}
          unit={s.maxSources === 0 ? "(all)" : "sounds"}
          hint="Keep only the highest-priority sounds when there is a lot going on. Priorities are set per sound type."
          onChange={(v) => update({ maxSources: Math.round(v) })}
        />
        <Toggle
          label="Sustained sounds (engines)"
          checked={s.sustainedLayer}
          hint="A soft continuous glow toward steady directional sounds such as vehicles."
          onChange={(v) => update({ sustainedLayer: v })}
        />
        {s.sustainedLayer && (
          <Slider
            label="Sustained brightness"
            value={s.sustainedGain}
            min={0.1}
            max={1.5}
            step={0.01}
            percent
            onChange={(v) => update({ sustainedGain: v })}
          />
        )}
      </Card>
    </div>
  );
}
