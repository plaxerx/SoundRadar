import { useState } from "react";
import type { SoundEvent } from "../types";
import { clockBearing } from "../types";
import type { AppData } from "./SettingsApp";
import { Card } from "./Controls";

export default function LogPage({ events, clearEvents, profile }: AppData) {
  const [frozen, setFrozen] = useState<SoundEvent[] | null>(null);
  const rows = frozen ?? events;
  const cat = (i: number) => profile.categories[i];

  return (
    <div className="page wide">
      <h1>Sound log</h1>
      <p className="lede">
        Every classified sound with the features the rules use. Use it to see why a sound got its colour, and to
        tune the rules on the Sounds & colours page.
      </p>
      <Card
        title={`${rows.length} recent sounds`}
        actions={
          <>
            <button className="btn ghost small" onClick={() => setFrozen(frozen ? null : [...events])}>
              {frozen ? "Resume" : "Pause"}
            </button>
            <button
              className="btn ghost small"
              onClick={() => {
                clearEvents();
                setFrozen(null);
              }}
            >
              Clear
            </button>
          </>
        }
      >
        <div className="log-scroll">
          <table className="log-table">
            <thead>
              <tr>
                <th>t (s)</th>
                <th>Dir</th>
                <th>Type</th>
                <th>Match</th>
                <th>Int</th>
                <th>levelDbfs</th>
                <th>attackDb</th>
                <th>decayDb</th>
                <th>centroidHz</th>
                <th>lfRatio</th>
                <th>hfRatio</th>
                <th>flatness</th>
                <th>diffuse</th>
                <th>bands</th>
              </tr>
            </thead>
            <tbody>
              {rows.map((e) => {
                const c = cat(e.category);
                const f = e.features;
                return (
                  <tr key={e.id} className={e.own ? "row-off" : ""}>
                    <td>{e.t.toFixed(2)}</td>
                    <td title={`${e.angle.toFixed(0)}°`}>{clockBearing(e.angle)}</td>
                    <td>
                      <span className="chip" style={{ background: c?.color ?? "#888" }} />
                      {c?.label ?? e.category}
                      {e.own && <span className="muted"> (own)</span>}
                    </td>
                    <td>{e.signature ? `${e.signature} ${e.score.toFixed(2)}` : "rule"}</td>
                    <td>{e.intensity.toFixed(2)}</td>
                    <td>{f.levelDbfs.toFixed(1)}</td>
                    <td>{f.attackDb.toFixed(1)}</td>
                    <td>{f.decayDb.toFixed(1)}</td>
                    <td>{Math.round(f.centroidHz)}</td>
                    <td>{f.lfRatio.toFixed(2)}</td>
                    <td>{f.hfRatio.toFixed(2)}</td>
                    <td>{f.flatness.toFixed(2)}</td>
                    <td>{f.diffuse.toFixed(2)}</td>
                    <td>{f.bands}</td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      </Card>
    </div>
  );
}
