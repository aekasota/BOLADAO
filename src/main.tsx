import "./lib/compat";
import React from "react";
import ReactDOM from "react-dom/client";
import "./theme/tokens.css";
import { App } from "./app/App";
import { setNostalgia } from "./theme/nostalgia/active";
import "./theme/nostalgia/index.css";
import { browserKey, chord, nativeMenu, useShortcuts } from "./app/shortcuts";

// The window is an app, not a browser tab: no reload, print or find, and no browser menu outside
// text fields. Capture phase, so no component can let these keys through; a chord the person
// assigned to an app command (say Ctrl + Shift + R) is left to that command.
window.addEventListener(
  "keydown",
  (e) => {
    if (browserKey(e) && !Object.values(useShortcuts.getState().keys).includes(chord(e))) e.preventDefault();
  },
  true,
);
window.addEventListener("contextmenu", (e) => {
  if (!nativeMenu(e.target instanceof Element ? e.target : null)) e.preventDefault();
});

// The settings arrive a moment after the first frame; the Nostalgia theme cannot wait for them, or
// its start-up screen would come after a flash of another theme.
const nostalgia = (window as unknown as { __BOLADAO_NOSTALGIA__?: boolean }).__BOLADAO_NOSTALGIA__;
if (nostalgia !== undefined) {
  document.documentElement.setAttribute("data-theme", "nostalgia");
  if (nostalgia) document.documentElement.setAttribute("data-nos-opening", "");
  setNostalgia(true);
}

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>
);
