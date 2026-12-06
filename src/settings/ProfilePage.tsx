import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { Category, Profile, Rule } from "../types";
import type { AppData } from "./SettingsApp";
import { Card, Select, Slider } from "./Controls";

export default function ProfilePage({ settings, update, profile, saveProfile, profiles }: AppData) {
  const [rulesText, setRulesText] = useState(() => JSON.stringify(profile.rules, null, 2));
  const [rulesError, setRulesError] = useState<string | null>(null);

  useEffect(() => {
    setRulesText(JSON.stringify(profile.rules, null, 2));
    setRulesError(null);
    // Only when a different profile is loaded, not on every colour change.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [profile.id, profile.rules.length]);

  const setCat = (i: number, patch: Partial<Category>) => {
    const categories = profile.categories.map((c, k) => (k === i ? { ...c, ...patch } : c));
    saveProfile({ ...profile, categories });
  };

  const applyRules = () => {
    try {
      const parsed = JSON.parse(rulesText) as Rule[];
      if (!Array.isArray(parsed)) throw new Error("Rules must be a JSON array");
      const ids = new Set(profile.categories.map((c) => c.id));
      for (const r of parsed) {
        if (!ids.has(r.category)) throw new Error(`Unknown category "${r.category}"`);
        if (typeof r.when !== "object") throw new Error(`Rule for ${r.category} needs a "when" object`);
      }
      saveProfile({ ...profile, rules: parsed.map((r) => ({ ...r, note: r.note ?? "" })) } as Profile);
      setRulesError(null);
    } catch (e) {
      setRulesError(String(e));
    }
  };

  const sigCount = (id: string) => profile.signatures.filter((s) => s.category === id).length;

  return (
    <div className="page">
      <h1>Sounds & colours</h1>
      <Card title="Game profile">
        <Select
          label="Profile"
          value={settings.profile}
          options={profiles.map((p) => ({ value: p.id, label: p.name }))}
          onChange={(v) => update({ profile: v })}
        />
        {profile.notes && <p className="hint notes">{profile.notes}</p>}
      </Card>

      <Card
        title="Sound types"
        subtitle="Colour, brightness and priority of each kind of sound. Priority decides which sounds stay when 'Show at most' limits the border."
      >
        <table className="cat-table">
          <thead>
            <tr>
              <th>On</th>
              <th>Colour</th>
              <th>Sound</th>
              <th>Brightness</th>
              <th>Priority</th>
              <th>Hold ×</th>
              <th>Signatures</th>
            </tr>
          </thead>
          <tbody>
            {profile.categories.map((c, i) => (
              <tr key={c.id} className={c.enabled ? "" : "row-off"} title={c.description}>
                <td>
                  <input type="checkbox" checked={c.enabled} onChange={(e) => setCat(i, { enabled: e.target.checked })} />
                </td>
                <td>
                  <input
                    type="color"
                    value={c.color}
                    onChange={(e) => setCat(i, { color: e.target.value })}
                    className="swatch"
                  />
                </td>
                <td>
                  <input className="text" value={c.label} onChange={(e) => setCat(i, { label: e.target.value })} />
                  <div className="muted small">{c.description}</div>
                </td>
                <td>
                  <input
                    type="range"
                    min={0}
                    max={1.5}
                    step={0.05}
                    value={c.brightness}
                    onChange={(e) => setCat(i, { brightness: Number(e.target.value) })}
                  />
                </td>
                <td>
                  <input
                    type="number"
                    className="num"
                    value={c.priority}
                    onChange={(e) => setCat(i, { priority: Math.round(Number(e.target.value)) || 0 })}
                  />
                </td>
                <td>
                  <input
                    type="number"
                    className="num"
                    step={0.1}
                    min={0.1}
                    value={c.holdScale}
                    onChange={(e) => setCat(i, { holdScale: Math.max(0.1, Number(e.target.value) || 1) })}
                  />
                </td>
                <td className="center">{sigCount(c.id) || ""}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </Card>

      <Card
        title="Classification rules"
        subtitle="Checked in order after weapon signatures; the first rule whose ranges all match picks the sound type. Features: levelDbfs, attackDb, lfRatio, hfRatio, centroidHz, flatness, decayDb, diffuse, bands. The Sound log shows these values for every sound, so rules can be tuned from real play."
        actions={
          <button
            className="btn ghost small"
            onClick={() =>
              invoke<Profile>("reset_profile")
                .then((p) => setRulesText(JSON.stringify(p.rules, null, 2)))
                .catch((e) => setRulesError(String(e)))
            }
          >
            Reset to built-in
          </button>
        }
      >
        <textarea
          className="code"
          spellCheck={false}
          value={rulesText}
          onChange={(e) => setRulesText(e.target.value)}
          rows={14}
        />
        {rulesError && <div className="banner error">{rulesError}</div>}
        <div className="row">
          <button className="btn primary" onClick={applyRules}>
            Apply rules
          </button>
        </div>
        <Slider
          label="Signature match threshold"
          value={profile.matchThreshold}
          min={0.5}
          max={0.99}
          step={0.01}
          hint="How close a sound must be to a learned weapon signature. Lower matches more sounds, and more wrongly."
          onChange={(v) => saveProfile({ ...profile, matchThreshold: v })}
        />
        <p className="hint">Reset keeps your learned signatures.</p>
      </Card>
    </div>
  );
}
