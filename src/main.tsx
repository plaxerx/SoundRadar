import React from "react";
import ReactDOM from "react-dom/client";
import { getCurrentWindow } from "@tauri-apps/api/window";
import Overlay from "./overlay/Overlay";
import SettingsApp from "./settings/SettingsApp";
import "./styles.css";

// One bundle, two kinds of window: the settings window and the edge strips
// (labels "edge-top", "edge-bottom", "edge-left", "edge-right").
const label = getCurrentWindow().label;
const edge = label.startsWith("edge-") ? label.slice(5) : null;
document.documentElement.classList.add(edge ? "is-overlay" : "is-settings");

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>{edge ? <Overlay edge={edge} /> : <SettingsApp />}</React.StrictMode>,
);
