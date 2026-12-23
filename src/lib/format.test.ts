import { it, expect, afterEach } from "vitest";
import { formatBytes, formatSpeedPrimary, quoteArgs } from "./format";
import { useSettingsStore } from "../stores/settingsStore";

const lang = (language: "pt" | "en" | "es") =>
  useSettingsStore.setState({ settings: { ...useSettingsStore.getState().settings, language } });
afterEach(() => lang("pt"));

it("tamanhos em base 1000, com a vírgula do idioma do app e espaço inseparável", () => {
  lang("pt");
  expect(formatBytes(25_000_000)).toBe("25,0\u00a0MB");
  expect(formatBytes(4_800_000)).toBe("4,8\u00a0MB");
  expect(formatBytes(150_000_000)).toBe("150\u00a0MB");
  expect(formatBytes(1_250_000_000)).toBe("1,25\u00a0GB");
  expect(formatBytes(700_000)).toBe("700\u00a0KB");
  expect(formatBytes(1)).toBe("1\u00a0KB");
  expect(formatBytes(0)).toBe("—");
  expect(formatBytes(null)).toBe("—");
  lang("en");
  expect(formatBytes(4_800_000)).toBe("4.8\u00a0MB");
  lang("es");
  expect(formatBytes(1_250_000_000)).toBe("1,25\u00a0GB");
});

it("velocidade em base 1000", () => {
  lang("pt");
  expect(formatSpeedPrimary(3_100_000)).toBe("3,1\u00a0MB/s");
  expect(formatSpeedPrimary(500_000)).toBe("500\u00a0KB/s");
  expect(formatSpeedPrimary(3_125_000, "bits_per_sec")).toBe("25,0\u00a0Mbps");
  lang("en");
  expect(formatSpeedPrimary(3_100_000)).toBe("3.1\u00a0MB/s");
});

it("argumentos extras com espaço voltam entre aspas, como o parser lê", () => {
  expect(quoteArgs(["--sleep-interval", "5"])).toBe("--sleep-interval 5");
  expect(quoteArgs(["--match-filter", "duration > 60"])).toBe('--match-filter "duration > 60"');
  expect(quoteArgs(['a"b', "c\\d", ""])).toBe('"a\\"b" "c\\\\d" ""');
});
