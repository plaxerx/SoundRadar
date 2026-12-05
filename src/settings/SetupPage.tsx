import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { ChannelTestStep } from "../types";
import type { AppData } from "./SettingsApp";
import { Card, Select, Slider, Toggle } from "./Controls";

const DEFAULT = "__default__";

function Meter({ name, db }: { name: string; db: number }) {
  const pct = Math.max(0, Math.min(100, ((db + 70) / 70) * 100));
  return (
    <div className="meter">
      <div className="meter-bar">
        <div className="meter-fill" style={{ height: `${pct}%` }} />
      </div>
      <span className="meter-name">{name}</span>
    </div>
  );
}

export default function SetupPage({ settings, update, status, scene, devices, refreshDevices }: AppData) {
  const [test, setTest] = useState<ChannelTestStep | null>(null);
  const [testing, setTesting] = useState(false);

  useEffect(() => {
    const un = listen<ChannelTestStep>("channel-test", (e) => {
      setTest(e.payload);
      if (e.payload.done) setTesting(false);
    });
    return () => {
      un.then((f) => f());
    };
  }, []);

  const deviceOptions = [
    { value: DEFAULT, label: "Windows default output" },
    ...devices.map((d) => ({
      value: d.name,
      label: `${d.name}${d.channels ? ` — ${d.channels} ch` : ""}${d.isVirtual ? "  (virtual)" : ""}${
        d.isDefault ? "  [default]" : ""
      }`,
    })),
  ];
  const passOptions = devices
    .filter((d) => d.name !== (settings.captureDevice ?? devices.find((x) => x.isDefault)?.name))
    .map((d) => ({ value: d.name, label: `${d.name}${d.channels ? ` — ${d.channels} ch` : ""}` }));

  const monitored = devices.find((d) =>
    settings.captureDevice ? d.name === settings.captureDevice : d.isDefault,
  );
  const channels = status?.channels ?? 0;
  const names = status?.channelNames ?? [];
  const dbs = scene?.channelDb ?? [];
  const virtualCable = devices.find((d) => d.isVirtual);

  const runTest = () => {
    setTesting(true);
    setTest(null);
    invoke("channel_test");
  };

  return (
    <div className="page">
      <h1>Audio setup</h1>
      <p className="lede">
        SoundScout reads the game's discrete surround channels, so it can place a sound anywhere around you,
        front and back. The best setup sends the game, and only the game, to a virtual 7.1 device that
        SoundScout monitors and passes on to your headset.
      </p>

      <Card
        title="Status"
        actions={
          <button className="btn ghost small" onClick={refreshDevices}>
            Refresh devices
          </button>
        }
      >
        <div className="status-grid">
          <div>
            <div className="k">Monitoring</div>
            <div className="v">{status?.captureDevice ?? "—"}</div>
          </div>
          <div>
            <div className="k">Format</div>
            <div className="v">
              {channels ? `${channels} ch · ${status?.layout} · ${(status!.sampleRate / 1000).toFixed(1)} kHz` : "—"}
            </div>
          </div>
          <div>
            <div className="k">Signal</div>
            <div className="v">{!status?.captureOk ? "No capture" : scene?.live ? "Audio live" : "Silent"}</div>
          </div>
          <div>
            <div className="k">Passthrough</div>
            <div className="v">
              {status?.passthrough
                ? status.passthrough.ok
                  ? `${status.passthrough.device} (${status.passthrough.channels} ch)${
                      status.passthrough.underruns ? ` · ${status.passthrough.underruns} dropouts` : ""
                    }`
                  : `Error: ${status.passthrough.error ?? "failed"}`
                : "Off"}
            </div>
          </div>
        </div>
        {status?.error && <div className="banner error">{status.error}</div>}
        {channels === 2 && (
          <div className="banner warn">
            The monitored device is stereo. Stereo carries left/right only: sounds behind you will show in front.
            Configure the device as 7.1 (step 2 below) for full direction.
          </div>
        )}
        {channels > 0 && (
          <div className="meters">
            {names.map((n, i) => (
              <Meter key={i} name={n} db={dbs[i] ?? -120} />
            ))}
          </div>
        )}
      </Card>

      <Card title="Routing">
        <Select
          label="Monitored device (the game's output)"
          value={settings.captureDevice ?? DEFAULT}
          options={deviceOptions}
          hint={
            monitored && monitored.channels < 6
              ? `${monitored.name} reports ${monitored.channels} channels. For front/back direction it needs to be set to 7.1 or 5.1.`
              : "SoundScout listens to this device with WASAPI loopback, the same API OBS uses."
          }
          onChange={(v) => update({ captureDevice: v === DEFAULT ? null : v })}
        />
        <Toggle
          label="Pass the audio through to my headset"
          checked={settings.passthroughEnabled}
          hint="Needed when the game outputs to a virtual device: you hear it through SoundScout, downmixed to your headset. Adds roughly 20–40 ms of audio delay."
          onChange={(v) =>
            update({
              passthroughEnabled: v,
              passthroughDevice: settings.passthroughDevice ?? passOptions[0]?.value ?? null,
            })
          }
        />
        {settings.passthroughEnabled && (
          <>
            <Select
              label="Headset / speakers"
              value={settings.passthroughDevice ?? ""}
              options={[{ value: "", label: "Choose a device…" }, ...passOptions]}
              onChange={(v) => update({ passthroughDevice: v || null })}
            />
            <Slider
              label="Passthrough volume"
              value={settings.passthroughVolume}
              min={0}
              max={2}
              step={0.01}
              percent
              onChange={(v) => update({ passthroughVolume: v })}
            />
            <Slider
              label="Passthrough buffer"
              value={settings.passthroughBufferMs}
              min={5}
              max={120}
              step={1}
              unit="ms"
              hint="Lower is less delay. Raise it if you hear crackles or the status shows dropouts."
              onChange={(v) => update({ passthroughBufferMs: Math.round(v) })}
            />
          </>
        )}
      </Card>

      <Card
        title="Channel test"
        subtitle="Plays a short noise burst on each speaker of the monitored device, clockwise from straight ahead. The border should light at each speaker's position in turn."
        actions={
          <button className="btn primary" disabled={testing} onClick={runTest}>
            {testing ? "Testing…" : "Run channel test"}
          </button>
        }
      >
        {test && !test.done && (
          <p className="test-step">
            Now playing: <strong>{test.name}</strong>
            {test.angle !== null && ` (${test.angle > 0 ? "+" : ""}${test.angle}°)`}
          </p>
        )}
        {test?.done && (test.error ? <div className="banner error">{test.error}</div> : <p>Done.</p>)}
      </Card>

      <Card title="First-time setup: a virtual 7.1 device for the game">
        <ol className="steps">
          <li>
            Install a virtual audio cable, for example VB-Audio Virtual Cable (free).
            {virtualCable ? (
              <span className="ok"> Found: {virtualCable.name}.</span>
            ) : (
              <span className="muted"> None detected yet.</span>
            )}
          </li>
          <li>
            Open the classic Sound control panel (<code>mmsys.cpl</code>) → <b>Playback</b> → select{" "}
            <b>CABLE Input</b> → <b>Configure</b> → choose <b>7.1 Surround</b> and finish the wizard. Under{" "}
            <b>Properties → Advanced</b>, pick 48000 Hz.
          </li>
          <li>
            Send only the game there: Windows Settings → System → Sound → <b>Volume mixer</b> → PUBG → Output device:{" "}
            <b>CABLE Input</b> (start the game first so it is listed). Keep Discord, music and the browser on your
            headset; they then never reach SoundScout.
          </li>
          <li>
            Here: set <b>Monitored device</b> to CABLE Input, turn on <b>passthrough</b> and pick your headset.
          </li>
          <li>
            Run the <b>channel test</b>. Each speaker should light its own spot on the border, and you should hear
            each burst in your headset.
          </li>
          <li>
            Run the game in <b>borderless windowed</b> mode. Nothing can draw over exclusive fullscreen without
            hooking the game, which SoundScout never does.
          </li>
        </ol>
        <p className="hint">
          Already have a 5.1/7.1 device (surround speakers, a USB 7.1 headset in surround mode)? Monitor it
          directly and leave passthrough off.
        </p>
      </Card>

      <Card title="App">
        <Toggle
          label="Start with Windows"
          checked={settings.startWithWindows}
          hint="Starts in the tray with the border running."
          onChange={(v) => update({ startWithWindows: v })}
        />
        <Toggle
          label="Start with this window hidden"
          checked={settings.startMinimized}
          onChange={(v) => update({ startMinimized: v })}
        />
        <div className="row">
          <button className="btn ghost small" onClick={() => invoke("open_config_dir")}>
            Open data folder
          </button>
        </div>
      </Card>
    </div>
  );
}
