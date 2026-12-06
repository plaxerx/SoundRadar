import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type {
  DeviceInfo,
  MonitorInfo,
  Profile,
  ProfileInfo,
  Scene,
  Settings,
  SoundEvent,
  Status,
} from "../types";
import SetupPage from "./SetupPage";
import BorderPage from "./BorderPage";
import DetectionPage from "./DetectionPage";
import ProfilePage from "./ProfilePage";
import LearnPage from "./LearnPage";
import LogPage from "./LogPage";

const PAGES = [
  { id: "setup", label: "Audio setup" },
  { id: "border", label: "Border" },
  { id: "detection", label: "Detection" },
  { id: "profile", label: "Sounds & colours" },
  { id: "learn", label: "Learn weapons" },
  { id: "log", label: "Sound log" },
] as const;
type PageId = (typeof PAGES)[number]["id"];

export interface AppData {
  settings: Settings;
  update: (patch: Partial<Settings>) => void;
  profile: Profile;
  saveProfile: (p: Profile) => void;
  profiles: ProfileInfo[];
  status: Status | null;
  scene: Scene | null;
  devices: DeviceInfo[];
  refreshDevices: () => void;
  monitors: MonitorInfo[];
  events: SoundEvent[];
  clearEvents: () => void;
}

const MAX_EVENTS = 300;

export default function SettingsApp() {
  const [page, setPage] = useState<PageId>("setup");
  const [settings, setSettings] = useState<Settings | null>(null);
  const [profile, setProfile] = useState<Profile | null>(null);
  const [profiles, setProfiles] = useState<ProfileInfo[]>([]);
  const [status, setStatus] = useState<Status | null>(null);
  const [scene, setScene] = useState<Scene | null>(null);
  const [devices, setDevices] = useState<DeviceInfo[]>([]);
  const [monitors, setMonitors] = useState<MonitorInfo[]>([]);
  const [events, setEvents] = useState<SoundEvent[]>([]);
  const pendingSave = useRef<number | undefined>(undefined);
  const pendingProfile = useRef<number | undefined>(undefined);
  const latestScene = useRef<Scene | null>(null);
  // The backend echoes every saved change as `settings-changed`. Ignoring the
  // echo of what this window just sent keeps a slider from jumping back while
  // it is still being dragged.
  const lastSent = useRef("");

  const refreshDevices = useCallback(() => {
    invoke<DeviceInfo[]>("list_audio_devices").then(setDevices);
    invoke<MonitorInfo[]>("list_monitors").then(setMonitors);
  }, []);

  useEffect(() => {
    invoke<Settings>("get_settings").then(setSettings);
    invoke<Profile>("get_profile").then(setProfile);
    invoke<ProfileInfo[]>("list_profiles").then(setProfiles);
    refreshDevices();
    const poll = window.setInterval(() => {
      invoke<Status>("get_status").then(setStatus);
    }, 700);
    invoke<Status>("get_status").then(setStatus);
    // Scenes arrive at 60 Hz; React only needs ~15 Hz for meters and text.
    const sceneTick = window.setInterval(() => setScene(latestScene.current), 66);
    const un = [
      listen<Scene>("scene", (e) => {
        latestScene.current = e.payload;
      }),
      listen<Settings>("settings-changed", (e) => {
        if (JSON.stringify(e.payload) !== lastSent.current) setSettings(e.payload);
      }),
      listen<Profile>("profile-changed", (e) => {
        setProfile(e.payload);
        invoke<ProfileInfo[]>("list_profiles").then(setProfiles);
      }),
      listen<SoundEvent[]>("sound-events", (e) =>
        setEvents((prev) => [...e.payload.reverse(), ...prev].slice(0, MAX_EVENTS)),
      ),
    ];
    return () => {
      window.clearInterval(poll);
      window.clearInterval(sceneTick);
      un.forEach((u) => u.then((f) => f()));
    };
  }, [refreshDevices]);

  const update = useCallback((patch: Partial<Settings>) => {
    setSettings((prev) => {
      if (!prev) return prev;
      const next = { ...prev, ...patch };
      window.clearTimeout(pendingSave.current);
      pendingSave.current = window.setTimeout(() => {
        lastSent.current = JSON.stringify(next);
        invoke("set_settings", { settings: next }).catch((e) => console.error(e));
      }, 80);
      return next;
    });
  }, []);

  const saveProfile = useCallback((p: Profile) => {
    setProfile(p);
    window.clearTimeout(pendingProfile.current);
    pendingProfile.current = window.setTimeout(() => {
      invoke("save_profile", { profile: p }).catch((e) => console.error(e));
    }, 150);
  }, []);

  if (!settings || !profile) {
    return <div className="loading">Loading…</div>;
  }

  const data: AppData = {
    settings,
    update,
    profile,
    saveProfile,
    profiles,
    status,
    scene,
    devices,
    refreshDevices,
    monitors,
    events,
    clearEvents: () => setEvents([]),
  };

  const capture = status?.captureOk ? (scene?.live ? "live" : "silent") : "error";
  const channels = status?.channels ?? 0;

  return (
    <div className="shell">
      <nav className="sidebar">
        <div className="brand">
          <div className="brand-mark" />
          <div>
            <div className="brand-name">SoundScout</div>
            <div className="brand-sub">{profile.name}</div>
          </div>
        </div>
        {PAGES.map((p) => (
          <button
            key={p.id}
            className={`nav-item ${page === p.id ? "active" : ""}`}
            onClick={() => setPage(p.id)}
          >
            {p.label}
          </button>
        ))}
        <div className="sidebar-foot">
          <div className={`pill pill-${capture}`}>
            {capture === "live" ? "Audio live" : capture === "silent" ? "No audio playing" : "No capture"}
          </div>
          {channels > 0 && (
            <div className={`pill ${channels >= 6 ? "pill-live" : "pill-warn"}`}>
              {channels >= 6 ? `${channels} ch surround` : channels === 2 ? "Stereo only" : `${channels} ch`}
            </div>
          )}
          <label className="toggle compact">
            <input
              type="checkbox"
              checked={settings.overlayEnabled}
              onChange={(e) => update({ overlayEnabled: e.target.checked })}
            />
            <span>Border on</span>
          </label>
          <div className="keys">
            <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>O</kbd> border
            <br />
            <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>S</kbd> this window
            <br />
            <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>T</kbd> test pattern
          </div>
          <button className="btn ghost small" onClick={() => invoke("quit_app")}>
            Quit
          </button>
        </div>
      </nav>
      <main className="content">
        {page === "setup" && <SetupPage {...data} />}
        {page === "border" && <BorderPage {...data} />}
        {page === "detection" && <DetectionPage {...data} />}
        {page === "profile" && <ProfilePage {...data} />}
        {page === "learn" && <LearnPage {...data} />}
        {page === "log" && <LogPage {...data} />}
      </main>
    </div>
  );
}
