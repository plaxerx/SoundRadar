import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { Signature } from "../types";
import type { AppData } from "./SettingsApp";
import { Card, Select } from "./Controls";

export default function LearnPage({ profile, scene }: AppData) {
  const learnable = profile.categories.filter((c) => c.id !== profile.sustainedCategory);
  const [category, setCategory] = useState(
    () => learnable.find((c) => c.id.startsWith("gun_"))?.id ?? learnable[0]?.id ?? "",
  );
  const [name, setName] = useState("");
  const [message, setMessage] = useState<{ ok: boolean; text: string } | null>(null);
  const learning = scene?.learning ?? null;

  const start = () => {
    setMessage(null);
    invoke("learn_start", { category, name });
  };
  const finish = () =>
    invoke<Signature>("learn_finish")
      .then((s) => setMessage({ ok: true, text: `Saved "${s.name}" from ${s.examples} sounds.` }))
      .catch((e) => setMessage({ ok: false, text: String(e) }));
  const cancel = () => invoke("learn_cancel");
  const remove = (id: string) => invoke("delete_signature", { id });

  const colour = (id: string) => profile.categories.find((c) => c.id === id)?.color ?? "#888";
  const label = (id: string) => profile.categories.find((c) => c.id === id)?.label ?? id;

  return (
    <div className="page">
      <h1>Learn weapons</h1>
      <p className="lede">
        Teach SoundScout what each weapon class sounds like in this game, measured from the game's own audio. In
        PUBG, go to <b>Training Mode</b>, pick up a weapon, choose its class here, press <b>Start</b>, fire 10–20
        shots, then <b>Save</b>. Learn each weapon you care about; a second signature recorded at a distance (a
        teammate firing far away) helps far shots match.
      </p>

      <Card title="Capture a signature">
        <Select
          label="Sound type"
          value={category}
          options={learnable.map((c) => ({ value: c.id, label: c.label }))}
          disabled={!!learning}
          onChange={setCategory}
        />
        <label className="field-label">
          <span>Name</span>
          <input
            className="text"
            placeholder="e.g. M416 close"
            value={name}
            disabled={!!learning}
            onChange={(e) => setName(e.target.value)}
          />
        </label>
        <div className="row">
          {!learning ? (
            <button className="btn primary" onClick={start} disabled={!category}>
              Start
            </button>
          ) : (
            <>
              <span className="learn-count">
                <span className="rec-dot" /> Listening — {learning.count} sound{learning.count === 1 ? "" : "s"}
              </span>
              <button className="btn primary" onClick={finish}>
                Save
              </button>
              <button className="btn ghost" onClick={cancel}>
                Cancel
              </button>
            </>
          )}
        </div>
        <p className="hint">
          While listening, keep other sounds down: every sound heard is collected, and the quietest ones (more than
          12 dB under the loudest) are dropped. Sounds that "Hide my own sounds" flags as yours are skipped, so set
          it to 0 (Detection page) while learning a weapon you fire yourself.
        </p>
        {message && <div className={`banner ${message.ok ? "ok" : "error"}`}>{message.text}</div>}
      </Card>

      <Card title={`Signatures in ${profile.name}`}>
        {profile.signatures.length === 0 ? (
          <p className="muted">None yet. Until weapons are learned, gunfire uses the general Gunfire colour.</p>
        ) : (
          <table className="sig-table">
            <thead>
              <tr>
                <th>Type</th>
                <th>Name</th>
                <th>Sounds</th>
                <th>Centroid</th>
                <th>Decay</th>
                <th />
              </tr>
            </thead>
            <tbody>
              {profile.signatures.map((s) => (
                <tr key={s.id}>
                  <td>
                    <span className="chip" style={{ background: colour(s.category) }} />
                    {label(s.category)}
                  </td>
                  <td>{s.name}</td>
                  <td>{s.examples}</td>
                  <td>{Math.round(s.centroidHz)} Hz</td>
                  <td>{s.decayDb.toFixed(1)} dB</td>
                  <td>
                    <button className="btn ghost small" onClick={() => remove(s.id)}>
                      Delete
                    </button>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </Card>
    </div>
  );
}
