import { create } from "zustand";
import type { Platform } from "../lib/platform";

/**
 * Shortcuts are stored as "Ctrl Shift V" on every system (Ctrl stands for ⌘ on macOS, as in
 * `chord`). This is the text people see: "Ctrl+Shift+V", or "⇧⌘V" on a Mac, in
 * Apple's order (⌃⌥⇧⌘, then the key) and without separators.
 */
export function keyLabel(stored: string, platform: Platform) {
  if (!stored) return "";
  const parts = stored.split(" ");
  if (platform !== "macos") return parts.join("+");
  const order = ["Alt", "Shift", "Ctrl"];
  const mac: Record<string, string> = { Ctrl: "⌘", Shift: "⇧", Alt: "⌥", Enter: "↩", Delete: "⌫", Tab: "⇥" };
  const mods = parts.filter((p) => order.includes(p)).sort((a, b) => order.indexOf(a) - order.indexOf(b));
  const keys = parts.filter((p) => !order.includes(p));
  return [...mods, ...keys].map((p) => mac[p] ?? p).join("");
}

const browserOnly = new Set(["F3", "F5", "F7"]);
/** Browser commands that make no sense in the app: reload, print, find, save page, view source. */
export function browserKey(e: Pick<KeyboardEvent, "key" | "ctrlKey" | "metaKey" | "altKey" | "shiftKey">) {
  if (browserOnly.has(e.key)) return true;
  if (!(e.ctrlKey || e.metaKey) || e.altKey) return false;
  const k = e.key.toLowerCase();
  if (k === "r") return true;
  return !e.shiftKey && ["p", "f", "g", "u", "s"].includes(k);
}

const textField =
  "textarea, [contenteditable=true], [contenteditable=''], input:not([type=checkbox]):not([type=radio]):not([type=range]):not([type=button]):not([type=submit]):not([type=file]):not([type=color])";
/** The WebView menu stays only where it helps: cut, copy and paste in text fields. */
export function nativeMenu(target: Element | null) {
  return !!target?.closest?.(textField);
}

export const defaults = {
  menu: "Ctrl K",
  studio: "Ctrl O",
  paste: "Ctrl Shift V",
  audio: "Ctrl Alt A",
  video: "Ctrl Alt V",
  phone: "Ctrl Shift M",
};
export type Shortcut = keyof typeof defaults;
export const ids = Object.keys(defaults) as Shortcut[];
const storage = "boladao.shortcuts.v1";

export function chord(
  event: Pick<KeyboardEvent, "key" | "ctrlKey" | "metaKey" | "altKey" | "shiftKey" | "getModifierState"> & {
    code?: string;
  },
) {
  // ⌥ on a Mac composes a character ("å" for A): the physical key then names the letter.
  const letter = /^[a-z]$/i.test(event.key)
    ? event.key
    : event.altKey && /^Key[A-Z]$/.test(event.code ?? "")
      ? event.code!.slice(3)
      : "";
  if (!(event.ctrlKey || event.metaKey) || event.getModifierState("AltGraph") || !letter) return "";
  if (event.shiftKey && event.altKey) return "";
  return "Ctrl " + (event.altKey ? "Alt " : event.shiftKey ? "Shift " : "") + letter.toUpperCase();
}

export function fixedCommand(event: Pick<KeyboardEvent,"key"|"altKey"|"shiftKey"|"ctrlKey"|"metaKey">){
  if(!(event.ctrlKey||event.metaKey)||event.altKey)return;
  if(event.shiftKey)return event.key.toLowerCase()==="p"?"pause":undefined;
  return new Map([["1","download"],["2","queue"],["3","library"],["4","settings"],[",","settings"]]).get(event.key);
}

export function conflict(keys: typeof defaults, id: Shortcut, key: string) {
  if (!/^Ctrl (?:Shift |Alt )[A-Z]$/.test(key) && key !== "Ctrl O" && key !== "Ctrl K") return true;
  if (
    [
      "Ctrl Shift P",
      "Ctrl Shift I",
      "Ctrl Shift J",
      "Ctrl Shift C",
      "Ctrl Shift N",
      "Ctrl Shift T",
      "Ctrl Shift W",
      "Ctrl Shift Z",
      "Ctrl Alt L",
      "Ctrl Shift L",
    ].includes(key)
  )
    return true;
  return ids.some((other) => other !== id && keys[other] === key);
}
export function readShortcuts(raw: string | null) {
  if (!raw) return defaults;
  try {
    const keys = JSON.parse(raw);
    if (ids.every((id) => typeof keys[id] === "string" && !conflict(keys, id, keys[id])))
      return Object.fromEntries(ids.map((id) => [id, keys[id]])) as typeof defaults;
  } catch {
    /* Corrupt settings should never disable the command menu. */
  }
  return defaults;
}
export const useShortcuts = create<{ keys: typeof defaults; save: (keys: typeof defaults) => void }>(
  (set) => ({
    keys: readShortcuts(
      typeof window === "undefined" ? null : (window.localStorage?.getItem(storage) ?? null),
    ),
    save: (keys) => {
      localStorage.setItem(storage, JSON.stringify(keys));
      set({ keys });
    },
  }),
);
