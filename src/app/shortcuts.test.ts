import { it, expect } from "vitest";
import { chord, conflict, readShortcuts, defaults, fixedCommand, keyLabel, browserKey, nativeMenu } from "./shortcuts";
it("mostra as teclas com o nome de cada sistema", () => {
  // "Ctrl+Shift+M" on Windows and Linux; Apple order (⌃⌥⇧⌘) with no separator on a Mac.
  expect(keyLabel("Ctrl Shift V", "windows")).toBe("Ctrl+Shift+V");
  expect(keyLabel("Ctrl Alt A", "linux")).toBe("Ctrl+Alt+A");
  expect(keyLabel("Ctrl Shift V", "macos")).toBe("⇧⌘V");
  expect(keyLabel("Ctrl Alt A", "macos")).toBe("⌥⌘A");
  expect(keyLabel("Ctrl ,", "macos")).toBe("⌘,");
  expect(keyLabel("Ctrl Shift", "windows")).toBe("Ctrl+Shift");
  expect(keyLabel("Ctrl Shift", "macos")).toBe("⇧⌘");
  expect(keyLabel("Ctrl Enter", "macos")).toBe("⌘↩");
  expect(keyLabel("", "macos")).toBe("");
});
it("no Mac, ⌘ ⌥ e uma letra grava a letra, não o caractere composto", () => {
  const mac = { key: "å", code: "KeyA", ctrlKey: false, metaKey: true, altKey: true, shiftKey: false, getModifierState: () => false };
  expect(chord(mac)).toBe("Ctrl Alt A");
  // Other layouts keep the letter they type.
  expect(chord({ ...mac, key: "a", code: "KeyQ" })).toBe("Ctrl Alt A");
  expect(chord({ ...mac, key: "1", code: "Digit1" })).toBe("");
});
it("bloqueia recarregar, imprimir e buscar do navegador, sem tocar nos atalhos do app", () => {
  const key = (k: string, m: Partial<KeyboardEvent> = {}) =>
    ({ key: k, ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, ...m }) as KeyboardEvent;
  for (const e of [
    key("F5"),
    key("F5", { ctrlKey: true }),
    key("r", { ctrlKey: true }),
    key("R", { ctrlKey: true, shiftKey: true }),
    key("p", { metaKey: true }),
    key("f", { ctrlKey: true }),
    key("F3"),
    key("F7"),
    key("u", { ctrlKey: true }),
    key("s", { ctrlKey: true }),
    key("g", { ctrlKey: true }),
  ])
    expect(browserKey(e)).toBe(true);
  for (const e of [
    key("r"),
    key("p", { ctrlKey: true, shiftKey: true }),
    key("v", { ctrlKey: true }),
    key("k", { ctrlKey: true }),
    key("a", { ctrlKey: true }),
    key("z", { ctrlKey: true }),
    key("F2"),
  ])
    expect(browserKey(e)).toBe(false);
});
it("menu de contexto só em campos de texto", () => {
  const at = (tag: string, extra: Record<string, unknown> = {}) =>
    ({ closest: (sel: string) => (sel.includes(tag) ? {} : null), ...extra }) as unknown as Element;
  expect(nativeMenu(at("input"))).toBe(true);
  expect(nativeMenu(at("textarea"))).toBe(true);
  expect(nativeMenu(at("[contenteditable=true]"))).toBe(true);
  expect(nativeMenu(at("div"))).toBe(false);
  expect(nativeMenu(null)).toBe(false);
});
it("encaminha comandos fixos sem capturar combinações modificadas",()=>{
  const key={key:"2",ctrlKey:true,metaKey:false,shiftKey:false,altKey:false};
  expect(fixedCommand(key)).toBe("queue");
  expect(fixedCommand({...key,ctrlKey:false,metaKey:true,key:","})).toBe("settings");
  expect(fixedCommand({...key,shiftKey:true,key:"P"})).toBe("pause");
  expect(fixedCommand({...key,altKey:true})).toBeUndefined();
  expect(fixedCommand({...key,shiftKey:true})).toBeUndefined();
});
it("preserva atalhos reservados e evita colisões", () => {
  expect(conflict(defaults, "video", "Ctrl Shift P")).toBe(true);
  expect(conflict(defaults, "phone", "Ctrl Alt V")).toBe(true);
  expect(conflict(defaults, "menu", "Ctrl V")).toBe(true);
  expect(conflict(defaults, "phone", "Ctrl Alt M")).toBe(false);
  expect(
    chord({
      key: "v",
      ctrlKey: true,
      altKey: true,
      metaKey: false,
      shiftKey: false,
      getModifierState: () => true,
    }),
  ).toBe("");
});
it("restaura padrões após corrupção e carrega configuração válida", () => {
  const keys = { ...defaults, menu: "Ctrl Shift K" };
  expect(readShortcuts("broken")).toEqual(defaults);
  expect(readShortcuts(JSON.stringify({ ...keys, paste: keys.phone }))).toEqual(defaults);
  expect(readShortcuts(JSON.stringify(keys))).toEqual(keys);
});
