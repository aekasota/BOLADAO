import type { Drawing } from "../active";
import { HALO } from "./base";

const BLUE = `fill="url(#nos-blue)" stroke="#0e2b72" stroke-linejoin="round"`;
const GREEN = `fill="url(#nos-green)" stroke="#17650e" stroke-linejoin="round"`;
const PAPER = `fill="url(#nos-paper)" stroke="#5a6d95" stroke-linejoin="round"`;
const METAL = `fill="url(#nos-metal)" stroke="#4a566f" stroke-linejoin="round"`;
const YELLOW = `fill="url(#nos-yellow)" stroke="#a87200" stroke-linejoin="round"`;

/** Edge light along the top left sides of a solid shape. */
const shine = (d: string, width = 1.5) =>
  `<path d="${d}" fill="none" stroke="#fff" stroke-width="${width}" stroke-linecap="round" stroke-linejoin="round" opacity=".6"/>`;
/** A thick line with a darker edge, for anything bent out of wire or drawn with a brush. */
const line = (d: string, edge: string, fill: string, outer: number, inner: number) =>
  `<path d="${d}" fill="none" stroke="${edge}" stroke-width="${outer}" stroke-linecap="round" stroke-linejoin="round"/><path d="${d}" fill="none" stroke="${fill}" stroke-width="${inner}" stroke-linecap="round" stroke-linejoin="round"/>`;

/** A blue arrow that moves something. */
const arrow = (d: string, light: string): Drawing => ({
  svg: `<path d="${d}" ${HALO} stroke-width="3.2"/><path d="${d}" ${BLUE} stroke-width="1.4"/>${shine(light)}`,
  small: `<path d="${d}" ${HALO} stroke-width="4.2"/><path d="${d}" ${BLUE} stroke-width="2.2"/>${shine(light, 1.8)}`,
});

/** A blue arrow that stops at a mark. */
const toLine = (x: number, d: string, light: string): Drawing => {
  const mark = (edge: number, fill: string) =>
    `<rect x="${x}" y="4" width="4" height="24" ${HALO} stroke-width="${edge + 2}"/><rect x="${x}" y="4" width="4" height="24" fill="${fill}" stroke="#2c3550" stroke-width="${edge}" stroke-linejoin="round"/>`;
  const { svg, small } = arrow(d, light);
  return { svg: mark(1.2, "url(#nos-metal)") + svg, small: mark(1.8, "#b9c4d8") + small };
};

const tick = (d: string, fill: string, outer: number, inner: number) => line(d, "#17650e", fill, outer, inner);

/** Drawn upright, then leaned; the light side stays on the top left. */
const pencil = (outline: number, detail: boolean) =>
  `<g transform="rotate(45 16 16)"><path d="M11.5 23.5V1.5q0-2.5 2.5-2.5h4q2.5 0 2.5 2.5v22L16 33.5z" fill="#f6d9a8" stroke="#6b4310" stroke-width="${outline}" stroke-linejoin="round"/>` +
  `<path d="M12 8h2.7v15.5H12z" fill="#fff0a0"/><path d="M14.7 8h2.8v15.5h-2.8z" fill="#ffcf33"/><path d="M17.5 8H20v15.5h-2.5z" fill="#d98e00"/>` +
  `<path d="M12 4.5h8V8h-8z" fill="${detail ? "url(#nos-metal)" : "#c3cddd"}"/><path d="M12 4.5V1.6Q12-.5 14.1-.5h3.8Q20-.5 20 1.6v2.9z" fill="#ef8a86"/>` +
  `<path d="M14.2 29.3h3.6L16 33.3z" fill="#1d2333"/></g>`;

const paperclip = (outer: number, inner: number) =>
  `<g transform="rotate(38 16 16) translate(-1.6 -1.6) scale(1.1)">${line("M23 10.5V21a7 7 0 0 1-14 0V8.5a4.6 4.6 0 0 1 9.2 0V20.5", "#33415f", "#b3c1db", outer, inner)}</g>`;

/** Two blades that cross at the screw, and their red rings: blue ones vanish on a title bar. */
const scissors = (edge: number, ring: number, outer: number, inner: number) => {
  const loop = (x: number) =>
    `<circle cx="${x}" cy="24.3" r="${ring + outer / 2}" ${HALO} stroke-width="2.8"/><circle cx="${x}" cy="24.3" r="${ring}" fill="none" stroke="#7d1206" stroke-width="${outer}"/><circle cx="${x}" cy="24.3" r="${ring}" fill="none" stroke="#ff6248" stroke-width="${inner}"/><path d="M${x - ring} 24.3a${ring} ${ring} 0 0 1 ${ring}-${ring}" fill="none" stroke="#ffd0c4" stroke-width="${inner * 0.45}" stroke-linecap="round"/>`;
  return (
    loop(8) +
    loop(24) +
    `<path d="M23 1.5L10.7 20.3l3 2.5L22.7 11Q24.8 7 23 1.5z" fill="#c3cddd" stroke="#3a4766" stroke-width="${edge}" stroke-linejoin="round"/>` +
    `<path d="M9 1.5l12.3 18.8-3 2.5L9.3 11Q7.2 7 9 1.5z" fill="#f3f6fb" stroke="#3a4766" stroke-width="${edge}" stroke-linejoin="round"/><circle cx="16" cy="15.8" r="1.2" fill="#2c3550"/>`
  );
};

const monitor = (x: number, y: number, edge: number) =>
  `<g transform="translate(${x} ${y})"><path d="M5.5 13.5h6l1 3h-8z" ${METAL} stroke-width="${edge}"/><rect x="0" y="0" width="17" height="13.5" rx="1.5" fill="#e6e1cf" stroke="#4a566f" stroke-width="${edge}"/><rect x="2.5" y="2.5" width="12" height="8.5" fill="url(#nos-blue)"/><path d="M2.5 2.5h12L2.5 8.5z" fill="#fff" opacity=".35"/></g>`;

const CUT = "M21.5 21.5l7 7M28.5 21.5l-7 7";
/** Plug and socket pulled apart; only the plug fits in the small size. */
const unplug: Drawing = {
  svg:
    `<g transform="rotate(-45 16 16)"><path d="M-5 16h9M28 16h9" stroke="#2c3550" stroke-width="3.6"/><path d="M9 12.7h8.5M9 19.3h8.5" stroke="#3a4766" stroke-width="3.7"/><path d="M10 12.7h6.7M10 19.3h6.7" stroke="#eef2f8" stroke-width="1.7"/>` +
    `<path d="M11 9.3v13.4H7.5q-5 0-5-6.7t5-6.7z" ${BLUE} stroke-width="1.3"/><path d="M21.5 9.3h3q5 0 5 6.7t-5 6.7h-3z" ${BLUE} stroke-width="1.3"/></g>` +
    line(CUT, "#8c1206", "#ff4f33", 5, 3),
  small:
    `<g transform="rotate(-45 16 16)"><path d="M-6 16H6" stroke="#2c3550" stroke-width="4.4"/><path d="M15 11.8h11M15 20.2h11" stroke="#33415f" stroke-width="5"/><path d="M15 11.8h9.5M15 20.2h9.5" stroke="#e3e9f3" stroke-width="2"/>` +
    `<path d="M16.5 7.5v17H11q-7.5 0-7.5-8.5T11 7.5z" ${BLUE} stroke-width="2"/></g>` +
    line(CUT, "#8c1206", "#ff4f33", 6.6, 3.4),
};

/** The handle of a trackbar: silver, with the green line. */
const thumb = (x: number, y: number, w: number, h: number, edge: number) =>
  `<rect x="${x}" y="${y}" width="${w}" height="${h}" rx="1.2" fill="url(#nos-paper)" stroke="#3b4a6b" stroke-width="${edge}"/>` +
  (w > h ? `<path d="M${x + 1} ${y + h / 2}h${w - 2}" stroke="#21a121" stroke-width="2.2"/>` : `<path d="M${x + w / 2} ${y + 1}v${h - 2}" stroke="#21a121" stroke-width="2.2"/>`);
const slot = (x: number, y: number, w: number, h: number) =>
  `<rect x="${x + 1}" y="${y + 1}" width="${w}" height="${h}" fill="#fff"/><rect x="${x}" y="${y}" width="${w}" height="${h}" fill="#6b7893"/>`;
/** Three handles; two larger ones in the small size. */
const upright: Drawing = {
  svg: slot(5.5, 2.5, 2.4, 27) + slot(14.8, 2.5, 2.4, 27) + slot(24.1, 2.5, 2.4, 27) + thumb(2.2, 17.5, 9, 6.5, 1.3) + thumb(11.5, 6, 9, 6.5, 1.3) + thumb(20.8, 20.5, 9, 6.5, 1.3),
  small: slot(8, 2, 2.6, 28) + slot(21.4, 2, 2.6, 28) + thumb(3, 17, 12.6, 8.5, 1.9) + thumb(16.4, 6, 12.6, 8.5, 1.9),
};
const level: Drawing = {
  svg: slot(2.5, 5.5, 27, 2.4) + slot(2.5, 14.8, 27, 2.4) + slot(2.5, 24.1, 27, 2.4) + thumb(18.5, 2.2, 6.5, 9, 1.3) + thumb(6, 11.5, 6.5, 9, 1.3) + thumb(15.5, 20.8, 6.5, 9, 1.3),
  small: slot(2, 8, 28, 2.6) + slot(2, 21.4, 28, 2.6) + thumb(17.5, 3, 8.5, 12.6, 1.9) + thumb(6, 16.4, 8.5, 12.6, 1.9),
};

/**
 * Two icons in one, for those that sit on a plain button here and beside coloured icons there.
 * `--nos-icon-color` on the button picks: `inline` for the colours, `none` for the flat glyph.
 */
const either = (flat: string, colour: string, start: "inline" | "none") =>
  `<g fill="currentColor">${flat}</g><g display="var(--nos-icon-color, ${start})">${colour}</g>`;
const RED = `fill="url(#nos-red)" stroke="#8c1206" stroke-linejoin="round"`;
const CROSS = "M1.9 4.3l2.4-2.4L8 5.6l3.7-3.7 2.4 2.4L10.4 8l3.7 3.7-2.4 2.4L8 10.4l-3.7 3.7-2.4-2.4L5.6 8z";
const PLUS = "M11.6 4.4h8.8v7.2h7.2v8.8h-7.2v7.2h-8.8v-7.2H4.4v-8.8h7.2z";
const FLAT_PLUS = `<path d="M13.9 8.3h4.2v5.6h5.6v4.2h-5.6v5.6h-4.2v-5.6H8.3v-4.2h5.6z"/>`;
const plus = (edge: number, light: number) =>
  either(FLAT_PLUS, `<path d="${PLUS}" ${GREEN} stroke-width="${edge}"/>${shine("M6.2 18V13.4h7.2V6.2h4.8", light)}`, "inline");
const BACK = "M5.3 23.6A12.8 12.8 0 1 0 10.4 5.8L8 1.4 1.7 14.6 16.6 16.2 13.8 11.4A7.1 7.1 0 1 1 10.3 20.7z";

const glyph = (svg: string): Drawing => ({ glyph: true, svg: `<g fill="currentColor">${svg}</g>` });
const SPEAKER = `<path d="M1 5.7h3L8 2v12L4 10.3H1z"/>`;
const GRIP = "M4.9 1.6h2v2h-2zM8.9 1.6h2v2h-2zM4.9 5.2h2v2h-2zM8.9 5.2h2v2h-2zM4.9 8.8h2v2h-2zM8.9 8.8h2v2h-2zM4.9 12.4h2v2h-2zM8.9 12.4h2v2h-2z";
/** Eight fading dots; the class on the icon turns it. */
const DOTS = [1, 0.86, 0.72, 0.58, 0.46, 0.34, 0.24, 0.16]
  .map((opacity, i) => {
    const angle = (-i * Math.PI) / 4;
    return `<circle cx="${(8 + 5.6 * Math.cos(angle)).toFixed(2)}" cy="${(8 + 5.6 * Math.sin(angle)).toFixed(2)}" r="1.7" opacity="${opacity}"/>`;
  })
  .join("");

/** Arrows, tools and the small flat glyphs that take the colour of the button they sit on. */
export const ACTIONS: Record<string, Drawing> = {
  ArrowDown: arrow("M11 3h10v12.5h7.5L16 29 3.5 15.5H11z", "M12.8 5v12.3H8"),
  ArrowUp: arrow("M11 29h10V16.5h7.5L16 3 3.5 16.5H11z", "M8 14.7l8-8.7M12.8 16.5v10.5"),
  ArrowLeft: {
    svg: `<circle cx="16" cy="16" r="14.3" fill="url(#nos-green)" stroke="#17650e" stroke-width="1.3"/><path d="M4.5 13.5C5.5 7.5 10.3 3.5 16 3.5s10.5 4 11.5 10c-7-3.5-16-3.5-23 0z" fill="#fff" opacity=".35"/><path d="M6 16l9.5-9v5.5H25v7h-9.5V25z" fill="#fff" stroke="#fff" stroke-linejoin="round"/>`,
    small: `<circle cx="16" cy="16" r="14.3" fill="url(#nos-green)" stroke="#17650e" stroke-width="2"/><path d="M5.5 16L15.5 6.5v5.7H26v7.6H15.5v5.7z" fill="#fff" stroke="#fff" stroke-linejoin="round"/>`,
  },
  ArrowDownToLine: {
    svg: `<rect x="2" y="20.5" width="28" height="9.5" rx="1.8" ${METAL}/><path d="M4.5 27h15" stroke="#4a566f" stroke-width="1.4"/><circle cx="25.5" cy="26.5" r="1.5" fill="#39ff2b" stroke="#17650e" stroke-width=".8"/><path d="M11 1.5h10V12h7.5L16 24.5 3.5 12H11z" ${GREEN} stroke-width="1.3"/>${shine("M12.8 3.5v10.2H8")}`,
    small: `<rect x="2" y="20.5" width="28" height="9.5" rx="1.5" ${METAL} stroke-width="1.9"/><rect x="22.5" y="25" width="3.5" height="2.5" fill="#2fbf1f"/><path d="M10.5 1.5h11V11H29L16 24.5 3 11h7.5z" ${GREEN} stroke-width="2"/>${shine("M12.8 4v9.3H9.5", 1.8)}`,
  },
  ArrowLeftToLine: toLine(3, "M8.5 16L19.5 5v6.5H29.5v9H19.5V27z", "M11.5 15.5l6.3-6.3M20 13.2h8"),
  ArrowRightToLine: toLine(25, "M23.5 16L12.5 5v6.5H2.5v9h10V27z", "M4.2 18.5v-5.3h10V9"),
  CheckCheck: {
    svg: tick("M4 16.5l5.5 6L20.5 7.5", "#2f9a1d", 6, 3.6) + tick("M11.5 18.5l6 6.5L29 9", "#4cc22f", 6.4, 4) + shine("M12 18.2l5.3 5.5L28 8.7", 1.2),
    small: tick("M3.8 16l5 5.5L18.5 8", "#2f9a1d", 6.2, 3) + tick("M12.5 18.5l5.5 6L28.5 9.5", "#4cc22f", 7, 3.6),
  },
  CopyCheck: {
    svg: `<path d="M2 1.5h11l5 5V21H2z" ${PAPER}/><path d="M9.5 7.5h12l5.5 5.5v17H9.5z" ${PAPER}/><path d="M21.5 7.5V13H27z" fill="#c9d6ee" stroke="#5a6d95" stroke-linejoin="round"/>` + tick("M13.5 22l5 5.5L29 16", "#4cc22f", 6, 3.6),
    small: `<path d="M2.5 2h16v18h-16z" ${PAPER} stroke-width="1.9"/><path d="M9.5 8.5h17V30h-17z" ${PAPER} stroke-width="1.9"/>` + tick("M13.5 20.5l5 5.5L28.5 14", "#4cc22f", 7.6, 4),
  },
  Network: {
    svg: `<path d="M21.5 17v8.5h-4" fill="none" stroke="#17650e" stroke-width="2.4"/>` + monitor(13.5, 1.5, 1.1) + monitor(1.5, 13, 1.1),
    small: monitor(13.5, 1.5, 1.9) + monitor(1.5, 13, 1.9),
  },
  Paperclip: { svg: paperclip(4.6, 2.3), small: paperclip(5, 2.2) },
  Pencil: { svg: pencil(1.4, true), small: pencil(2.2, false) },
  PenLine: {
    svg: `<path d="M3 29h20" ${HALO} stroke-width="4.2" stroke-linecap="round"/><path d="M3 29h20" stroke="#1f4fb5" stroke-width="2.4" stroke-linecap="round"/><g transform="translate(3.5 .5) scale(.84)">${pencil(1.5, true)}</g>`,
    small: `<path d="M2 29h22" ${HALO} stroke-width="5"/><path d="M2 29h22" stroke="#1f4fb5" stroke-width="3"/><g transform="translate(4 .5) scale(.82)">${pencil(2.4, false)}</g>`,
  },
  Undo2: arrow("M13.5 3.5v6h4.5c7.5 0 11.5 4.3 11.5 10 0 5-3 8.5-8 9.5 2.5-2.3 3.3-4.7 3-7-.5-3.8-3-5.5-6.5-5.5h-4.5v6.5L2.5 13.2z", "M5 13l6.7-6M15.5 11.3h3c4 0 6.7 1.5 8 4"),
  Redo2: arrow("M18.5 3.5v6H14C6.5 9.5 2.5 13.8 2.5 19.5c0 5 3 8.5 8 9.5-2.5-2.3-3.3-4.7-3-7 .5-3.8 3-5.5 6.5-5.5h4.5v6.5l11-9.8z", "M4.5 18c.5-4.3 4-6.7 9.5-6.7h6.3V7.5"),
  Scissors: { svg: scissors(1.3, 4.5, 4.4, 2.7), small: scissors(2, 4.6, 4.6, 2.6) },
  Send: {
    svg: `<rect x="1.5" y="4.5" width="24" height="17.5" rx="1" ${PAPER} stroke-width="1.2"/><path d="M2 21.5l8.5-8M25 21.5l-8.5-8" stroke="#9fb1d3" stroke-width="1.2"/><path d="M2 5l11.5 9.5L25 5" fill="none" stroke="#5a6d95" stroke-width="1.5" stroke-linejoin="round"/><path d="M12.5 19.5h9V14L31 22.5 21.5 31v-5.5h-9z" ${GREEN} stroke-width="1.3"/>${shine("M14.3 23.5v-2.2h9v-3")}`,
    small: `<rect x="1.5" y="3.5" width="25" height="19" ${PAPER} stroke-width="1.9"/><path d="M2 4.5l12 10 12-10" fill="none" stroke="#5a6d95" stroke-width="2" stroke-linejoin="round"/><path d="M11 18.5h9.5V12.5L31 22 20.5 31.2v-6H11z" ${GREEN} stroke-width="2"/>`,
  },
  Sliders: upright,
  SlidersHorizontal: level,
  Sparkles: {
    svg: `<path d="M13 5.5Q15.5 15.5 25.5 18 15.5 20.5 13 30.5 10.5 20.5.5 18 10.5 15.5 13 5.5z" ${YELLOW} stroke-width="1.3"/><path d="M25.5 1Q26.7 5.8 31.5 7 26.7 8.2 25.5 13 24.3 8.2 19.5 7 24.3 5.8 25.5 1zM26 22Q26.9 25.6 30.5 26.5 26.9 27.4 26 31 25.1 27.4 21.5 26.5 25.1 25.6 26 22z" ${YELLOW}/>`,
    small: `<path d="M12.5 5.5Q16 14.5 25 18 16 21.5 12.5 30.5 9 21.5 1 18 9 14.5 12.5 5.5z" ${YELLOW} stroke-width="2.2"/><path d="M25 1.5Q26.5 5.5 30.5 7 26.5 8.5 25 12.5 23.5 8.5 19.5 7 23.5 5.5 25 1.5z" ${YELLOW} stroke-width="1.7"/>`,
  },
  Star: {
    svg: `<path d="M16 2.3L19.9 12l10.4.7-8 6.6 2.5 10.1-8.8-5.5-8.8 5.5 2.5-10.1-8-6.6L12.1 12z" ${YELLOW} stroke-width="1.5"/>${shine("M5 13.8l8.3-.5L16 6.5")}`,
    small: `<path d="M16 2L20.1 11.5l10.2.9-7.6 6.9 2.1 10.2L16 24.2l-8.8 5.3 2.1-10.2-7.6-6.9 10.2-.9z" ${YELLOW} stroke-width="2.3"/>`,
  },
  Terminal: {
    svg: `<rect x="1.5" y="3" width="29" height="26" rx="2" fill="#e9eef8" stroke="#1b2f6b"/><rect x="2.5" y="4" width="27" height="5.5" fill="url(#nos-blue)"/><rect x="3.5" y="10" width="25" height="17.5" fill="#000"/><path d="M7 13.5l5.5 4.5L7 22.5M15 23.5h9" fill="none" stroke="#fff" stroke-width="2.2"/>`,
    small: `<rect x="1.5" y="3" width="29" height="26" rx="1" fill="#000" stroke="#1b2f6b" stroke-width="2"/><rect x="2.5" y="4" width="27" height="6" fill="#2f6fe0"/><path d="M6.5 13.5l5.5 5-5.5 5M15 24.5h10" fill="none" stroke="#fff" stroke-width="2.8"/>`,
  },
  Unplug: unplug,

  Play: glyph(`<path d="M4.2 2v12L14 8z"/>`),
  Pause: glyph(`<path d="M4 3h3v10H4zM9 3h3v10H9z"/>`),
  SkipBack: glyph(`<path d="M2.5 3h2.3v10H2.5zM13.5 2.5v11L5.3 8z"/>`),
  SkipForward: glyph(`<path d="M11.2 3h2.3v10h-2.3zM2.5 2.5v11L10.7 8z"/>`),
  // The player gives no size and gets the flat one; everywhere else it is 14 to 18 px and means "put back".
  RotateCcw: {
    svg: `<g fill="currentColor" transform="scale(2)"><path d="M3.2 10.3A5.1 5.1 0 1 0 5.7 4" fill="none" stroke="currentColor" stroke-width="2.1"/><path d="M1.3 7.1L4 1.1l3.7 5.5z"/></g>`,
    small: arrow(BACK, "M4.4 12.5L8.2 4.6M14 6.9A10.6 10.6 0 0 1 26 13").small,
  },
  RotateCw: glyph(`<path d="M12.8 10.3A5.1 5.1 0 1 1 10.3 4" fill="none" stroke="currentColor" stroke-width="2.1"/><path d="M14.7 7.1L12 1.1 8.3 6.6z"/>`),
  Repeat: glyph(`<path d="M2.2 8.2V6.5q0-2.3 2.3-2.3H10M13.8 7.8v1.7q0 2.3-2.3 2.3H6" fill="none" stroke="currentColor" stroke-width="2"/><path d="M9.7 1v6.4l4.5-3.2zM6.3 8.6V15l-4.5-3.2z"/>`),
  Volume2: glyph(`${SPEAKER}<path d="M9.9 5.7q1.7 2.3 0 4.6M12 3.5q3.5 4.5 0 9" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/>`),
  VolumeX: glyph(`${SPEAKER}<path d="M10 5.4l5.2 5.2M15.2 5.4L10 10.6" fill="none" stroke="currentColor" stroke-width="2.1"/>`),
  LoaderCircle: glyph(DOTS),
  MoreHorizontal: glyph(`<circle cx="3" cy="8" r="1.7"/><circle cx="8" cy="8" r="1.7"/><circle cx="13" cy="8" r="1.7"/>`),
  GripVertical: glyph(`<path d="${GRIP}"/>`),
  ChevronDown: glyph(`<path d="M2.5 6.2l2.1-2.1L8 7.5l3.4-3.4 2.1 2.1L8 11.7z"/>`),
  ChevronLeft: glyph(`<path d="M10.9 2.5v11L4.7 8z"/>`),
  ChevronRight: glyph(`<path d="M5.1 2.5v11L11.3 8z"/>`),
  Plus: { svg: plus(1.4, 1.4), small: plus(1.8, 1.7) },
  Minus: glyph(`<path d="M3 6.6h10v2.8H3z"/>`),
  // As on a window: a frame with a heavy top, two of them stacked, and a plain cross.
  Maximize2: glyph(`<path fill-rule="evenodd" d="M2 2h12v12H2zM3.33 4.67v8h9.34v-8z"/>`),
  Minimize2: glyph(`<path fill-rule="evenodd" d="M2 6h8.67v8H2zM3.33 8.67v4h6v-4z"/><path d="M5.33 2H14v8h-2V8.67h.67v-4h-6V5H5.33z"/>`),
  Square: glyph(`<path fill-rule="evenodd" d="M2 6h8.67v8H2zM3.33 8.67v4h6v-4z"/><path d="M5.33 2H14v8h-2V8.67h.67v-4h-6V5H5.33z"/>`),
  X: {
    glyph: true,
    svg: either(
      `<path d="M2.4 4.1l1.7-1.7L8 6.3l3.9-3.9 1.7 1.7L9.7 8l3.9 3.9-1.7 1.7L8 9.7l-3.9 3.9-1.7-1.7L6.3 8z"/>`,
      `<path d="${CROSS}" ${HALO} stroke-width="2.2"/><path d="${CROSS}" ${RED} stroke-width="1.1"/>${shine("M3.2 4.3l1.1-1.1L8 6.9", 0.9)}`,
      "none",
    ),
  },
};
