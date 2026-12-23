import type { Drawing } from "../active";

/** Keeps blue on blue readable: in a title bar, or when the row is selected. */
export const HALO = `fill="none" stroke="#fff" stroke-linejoin="round" opacity=".55"`;

const PAGE = `<path d="M6 2h14l7 7v21H6z" fill="url(#nos-paper)" stroke="#5f719a" stroke-width="1.4" stroke-linejoin="round"/><path d="M20 2v7h7z" fill="#d3def2" stroke="#5f719a" stroke-width="1.4" stroke-linejoin="round"/>`;
const PAGE_SMALL = `<path d="M4.5 1.5H19.5L27 9V30.5H4.5z" fill="url(#nos-paper)" stroke="#5a6d95" stroke-width="1.8" stroke-linejoin="round"/><path d="M19.5 1.5V9H27z" fill="#c9d6ee" stroke="#5a6d95" stroke-width="1.8" stroke-linejoin="round"/>`;

/** A sheet with a blue note: every sound file. */
const sound: Drawing = {
  svg: `${PAGE}<path d="M12.5 24V14l9-2.2v10" fill="none" stroke="#123b9c" stroke-width="2"/><path d="M12.5 14.5l9-2.2v2.6l-9 2.2z" fill="#123b9c"/><ellipse cx="10.4" cy="24.2" rx="3.2" ry="2.5" fill="url(#nos-blue)" stroke="#123b9c"/><ellipse cx="19.4" cy="22" rx="3.2" ry="2.5" fill="url(#nos-blue)" stroke="#123b9c"/>`,
  small: `${PAGE_SMALL}<path d="M12.8 24.5V14l9.5-2.6V22" fill="none" stroke="#123b9c" stroke-width="2.6"/><path d="M11.5 13.2l12.1-3.3v4.6l-12.1 3.3z" fill="#123b9c"/><ellipse cx="10.6" cy="24.6" rx="3.7" ry="3" fill="#2f6fe0" stroke="#123b9c" stroke-width="1.4"/><ellipse cx="20" cy="22.2" rx="3.7" ry="3" fill="#2f6fe0" stroke="#123b9c" stroke-width="1.4"/>`,
};

const holes = (xs: number[], ys: number[], w: number, h: number) =>
  `<path d="${xs.flatMap((x) => ys.map((y) => `M${x} ${y}h${w}v${h}h-${w}z`)).join("")}" fill="#eef2fa"/>`;

/** A frame of film with a small landscape: every video. */
const film: Drawing = {
  svg: `<rect x="2.5" y="5" width="27" height="22" rx="1.5" fill="#3a4257" stroke="#1d2333"/><rect x="8" y="7.5" width="16" height="17" fill="url(#nos-sky)"/><path d="M8 19q7-5 16 0v5.5H8z" fill="#5fb336"/>${holes([4, 25.4], [7.5, 12.3, 17.1, 21.9], 2.6, 2.8)}`,
  small: `<rect x="1.5" y="4" width="29" height="24" rx="1.5" fill="#2b3247" stroke="#1d2333" stroke-width="1.6"/><rect x="8.5" y="7" width="15" height="18" fill="url(#nos-sky)"/><path d="M8.5 18.5q7-4.5 15 0V25h-15z" fill="#4fa62a"/>${holes([3.5, 25.3], [7, 14.1, 21.2], 3.2, 3.8)}`,
};

const keys = (xs: number[], ys: number[], w: number, h: number) =>
  `<path d="${xs.flatMap((x) => ys.map((y) => `M${x} ${y}h${w}v${h}h-${w}z`)).join("")}" fill="#eaf1ff"/>`;
/** Outline of the phone with its antenna, for the light edge around it. */
const PHONE = "M19.5 5.7V3.2a1.5 1.5 0 0 1 3 0v2.8A4 4 0 0 1 24 9.7V26a4 4 0 0 1-4 4h-8a4 4 0 0 1-4-4V9.7a4 4 0 0 1 4-4z";
const PHONE_SMALL = "M18.8 5.6V3.1a1.5 1.5 0 0 1 1.5-1.5h1a1.5 1.5 0 0 1 1.5 1.5v3A4 4 0 0 1 25 9.6v16.2a4 4 0 0 1-4 4H11a4 4 0 0 1-4-4V9.6a4 4 0 0 1 4-4z";
const bars = (rows: [number, string, string][], w: number, h: number) =>
  rows.map(([y, left, right]) => `<path d="M6.5 ${y}h${w}v${h}h-${w}z" fill="${left}"/><path d="M${25.5 - w} ${y}h${w}v${h}h-${w}z" fill="${right}"/>`).join("");
const DIM = "#0b5a12";
const LIT = "#39ff2b";

/** Drawn for this theme, lit from the top left. Gradients come from `defs.ts`. */
export const BASE: Record<string, Drawing> = {
  FolderOpen: {
    svg: `<path d="M3 9q0-2 2-2h7l3 3h10q2 0 2 2v14H3z" fill="url(#nos-gold-back)" stroke="#9c6b0c" stroke-width="1.4"/><path d="M7.5 14H30.5l-4 12.5q-.3 1-1.4 1H3.3z" fill="url(#nos-gold)" stroke="#b27c10" stroke-linejoin="round" stroke-width="1.4"/><path d="M8.5 15.3h20.3" stroke="#fffbe0" stroke-width="1.2" opacity=".9"/>`,
    small: `<path d="M2 8q0-2 2-2h7.5l3.5 3.5h10q2 0 2 2V27H2z" fill="url(#nos-gold-back)" stroke="#8a5c06" stroke-width="1.8" stroke-linejoin="round"/><path d="M7.5 14H31l-4.5 13.5H2.5z" fill="url(#nos-gold)" stroke="#a06d0a" stroke-width="1.8" stroke-linejoin="round"/>`,
  },
  Search: {
    svg: `<path d="M20.5 20.5L27.5 27.5" fill="none" stroke="#7a4a12" stroke-width="7" stroke-linecap="round" stroke-linejoin="round"/><path d="M20.5 20.5L27.5 27.5" fill="none" stroke="#d99a3c" stroke-width="4.4" stroke-linecap="round" stroke-linejoin="round"/><circle cx="13" cy="13" r="9.3" fill="url(#nos-lens)" stroke="#5b6f93" stroke-width="2.6"/><path d="M7.5 12q1-4.5 5.5-5.2" fill="none" stroke="#fff" stroke-width="1.8" stroke-linecap="round"/>`,
    small: `<path d="M21 21l6.5 6.5" stroke="#7a4a12" stroke-width="7.6" stroke-linecap="round"/><path d="M21 21l6.5 6.5" stroke="#e0a244" stroke-width="4" stroke-linecap="round"/><circle cx="13" cy="13" r="9.5" fill="url(#nos-lens)" stroke="#4a5e86" stroke-width="3.2"/><path d="M8 12q1-3.7 4.7-4.5" fill="none" stroke="#fff" stroke-width="2.2" stroke-linecap="round"/>`,
  },
  Music: sound,
  Music2: sound,
  FileAudio: sound,
  FileAudio2: sound,
  Film: film,
  FileVideo: film,
  FileVideo2: film,
  Trash2: {
    svg: `<path d="M7 8h18l-2.3 21.5H9.3z" fill="url(#nos-glass)" stroke="#517099" stroke-width="1.4"/><path d="M11.5 11l1 16M16 11v16M20.5 11l-1 16" stroke="#fff" stroke-width="1.5" opacity=".8"/><ellipse cx="16" cy="8" rx="9.8" ry="3" fill="#dcecf8" stroke="#517099" stroke-width="1.4"/><path d="M16 14.5l4 6.5h-8z" fill="none" stroke="#2f9a1d" stroke-width="2.3" stroke-linejoin="round"/>`,
    small: `<path d="M5.5 7h21L23.8 30.5H8.2z" fill="url(#nos-glass)" stroke="#456591" stroke-width="1.9" stroke-linejoin="round"/><ellipse cx="16" cy="6.8" rx="11" ry="3.8" fill="#e8f3fb" stroke="#456591" stroke-width="1.9"/><path d="M16 15.5l4.5 8h-9z" fill="none" stroke="#1f8a12" stroke-width="3" stroke-linejoin="round"/>`,
  },
  Smartphone: {
    svg: `<path d="${PHONE}" ${HALO} stroke-width="3.6"/><rect x="19.5" y="1.7" width="3" height="8" rx="1.5" fill="#8d9ab6" stroke="#2c3550" stroke-width="1.2"/><rect x="8" y="5.7" width="16" height="24.3" rx="4" fill="url(#nos-blue)" stroke="#0e2b72" stroke-width="1.4"/><path d="M9.6 26V9.8q0-2.5 2.5-2.5h8.5" fill="none" stroke="#fff" stroke-width="1.5" stroke-linecap="round" opacity=".75"/><rect x="11.3" y="9.7" width="9.9" height="7.3" rx="1" fill="#c5e88a" stroke="#0e2b72" stroke-width="1.3"/>${keys([11.8, 15.1, 18.4], [19.9, 22.8, 25.7], 2.3, 1.7)}`,
    small: `<path d="${PHONE_SMALL}" ${HALO} stroke-width="4.6"/><rect x="18.8" y="1.6" width="4" height="9" rx="1.5" fill="#97a4bf" stroke="#2c3550" stroke-width="1.4"/><rect x="7" y="5.6" width="18" height="24.2" rx="4" fill="url(#nos-blue)" stroke="#0e2b72" stroke-width="1.8"/><path d="M8.9 25.5V10q0-2.5 2.5-2.5h9.4" fill="none" stroke="#fff" stroke-width="1.9" stroke-linecap="round" opacity=".75"/><rect x="11.2" y="10.2" width="10.5" height="7.2" fill="#cdf08f" stroke="#0e2b72" stroke-width="1.3"/>${keys([11, 15.1, 19.2], [20.2, 24.5], 2.8, 2.6)}`,
  },
  Wrench: {
    svg: `<path d="M8 25L20.5 12.5" fill="none" stroke="#56627c" stroke-width="8" stroke-linecap="round" stroke-linejoin="round"/><path d="M8 25L20.5 12.5" fill="none" stroke="#cbd4e2" stroke-width="5.4" stroke-linecap="round" stroke-linejoin="round"/><path d="M29 8.5a7.5 7.5 0 1 1-6-6L19.8 7l1 4.2 4.2 1z" fill="url(#nos-metal)" stroke="#56627c" stroke-linejoin="round" stroke-width="1.4"/>`,
    small: `<path d="M7.5 25L20.5 12" fill="none" stroke="#414d68" stroke-width="9" stroke-linecap="round"/><path d="M7.5 25L20.5 12" fill="none" stroke="#d3dbe8" stroke-width="5.2" stroke-linecap="round"/><path d="M29.5 8.5a8 8 0 1 1-6.5-6.5L19.5 7l1 4.5 4.5 1z" fill="url(#nos-metal)" stroke="#414d68" stroke-width="1.9" stroke-linejoin="round"/>`,
  },
  ExternalLink: {
    svg: `<rect x="3" y="7" width="21" height="20" fill="#fff" stroke="#1f4fb5" stroke-width="1.4"/><rect x="3" y="7" width="21" height="5" fill="url(#nos-blue)" stroke="#1f4fb5" stroke-width="1.4"/><path d="M14 21l8.5-8.5L19 9h11v11l-3.5-3.5L18 25z" fill="url(#nos-green)" stroke="#17650e" stroke-linejoin="round" stroke-width="1.4"/>`,
    small: `<rect x="2" y="6" width="22" height="22.5" fill="#fff" stroke="#1f4fb5" stroke-width="1.9"/><path d="M2 6h22v6H2z" fill="#2f6fe0" stroke="#1f4fb5" stroke-width="1.9"/><path d="M11.5 21.5l8.8-8.8L16 8.5h14.5V23l-4.3-4.3-8.8 8.8z" fill="url(#nos-green)" stroke="#17650e" stroke-width="1.9" stroke-linejoin="round"/>`,
  },
  RefreshCw: {
    svg: `<path d="M3.1 14.6A13 13 0 0 1 21.7 4.3L23.3 1L28.6 10.6L17.7 12.5L19.3 9.2A7.6 7.6 0 0 0 8.4 15.2zM28.9 17.4A13 13 0 0 1 10.3 27.7L8.7 31L3.4 21.4L14.3 19.5L12.7 22.8A7.6 7.6 0 0 0 23.6 16.8z" fill="url(#nos-green)" stroke="#17650e" stroke-width="1.2" stroke-linejoin="round"/><path d="M5 13.5A11.5 11.5 0 0 1 20.5 5.8" fill="none" stroke="#efffe6" stroke-width="1.3" stroke-linecap="round" opacity=".7"/>`,
    small: `<path d="M2.7 14.6A13.4 13.4 0 0 1 21.9 4L23.5 .5L29.1 11L17.4 13.1L19.1 9.7A7 7 0 0 0 9 15.3zM29.3 17.4A13.4 13.4 0 0 1 10.1 28L8.5 31.5L2.9 21L14.6 18.9L12.9 22.3A7 7 0 0 0 23 16.7z" fill="url(#nos-green)" stroke="#17650e" stroke-width="1.9" stroke-linejoin="round"/>`,
  },
  Copy: {
    svg: `<g transform="translate(-3 -1) scale(.82)">${PAGE}</g><g transform="translate(8 6.5) scale(.82)">${PAGE}<path d="M10 14h13M10 18h13M10 22h9" stroke="#7f9bd0" stroke-width="1.7"/></g>`,
    small: `<path d="M2 1.5h12l5 5V21H2z" fill="url(#nos-paper)" stroke="#5a6d95" stroke-width="1.9" stroke-linejoin="round"/><path d="M11.5 10h12l6 6v14.5h-18z" fill="url(#nos-paper)" stroke="#5a6d95" stroke-width="1.9" stroke-linejoin="round"/><path d="M15 17.5h7M15 21.5h11M15 25.5h11" stroke="#5f82c6" stroke-width="1.9"/>`,
  },
  ListX: {
    svg: `${PAGE}<path d="M10 9h7M10 13h12M10 17h7" stroke="#7f9bd0" stroke-width="1.7"/><g transform="translate(13 14) scale(.52)"><path d="M7 7L25 25M25 7L7 25" fill="none" stroke="#8c1206" stroke-width="9" stroke-linecap="round" stroke-linejoin="round"/><path d="M7 7L25 25M25 7L7 25" fill="none" stroke="#ef4a30" stroke-width="6" stroke-linecap="round" stroke-linejoin="round"/></g>`,
    small: `${PAGE_SMALL}<path d="M8.5 9h7M8.5 14h10" stroke="#5f82c6" stroke-width="2.2"/><path d="M16 18.5l11 10M27 18.5l-11 10" stroke="#8c1206" stroke-width="7" stroke-linecap="round"/><path d="M16 18.5l11 10M27 18.5l-11 10" stroke="#ff4f33" stroke-width="3.8" stroke-linecap="round"/>`,
  },
  Check: {
    svg: `<path d="M7 17l6.5 7L26 8" fill="none" stroke="#17650e" stroke-width="7.5" stroke-linecap="round" stroke-linejoin="round"/><path d="M7 17l6.5 7L26 8" fill="none" stroke="#4cc22f" stroke-width="4.8" stroke-linecap="round" stroke-linejoin="round"/><path d="M7 16.2l6.3 6.5L25.2 7.6" fill="none" stroke="#d3ffbf" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round" opacity=".8"/>`,
    small: `<path d="M6.5 17l7 7.5L26 7.5" fill="none" stroke="#17650e" stroke-width="8.6" stroke-linecap="round" stroke-linejoin="round"/><path d="M6.5 17l7 7.5L26 7.5" fill="none" stroke="#4cc22f" stroke-width="4.8" stroke-linecap="round" stroke-linejoin="round"/>`,
  },
  Bell: {
    svg: `<path d="M16 3.5c6 0 8 5 8 10 0 5 1.5 7.5 3.5 9.5h-23C6.5 21 8 18.5 8 13.5c0-5 2-10 8-10z" fill="url(#nos-yellow)" stroke="#9a6a00" stroke-width="1.4"/><ellipse cx="16" cy="25.5" rx="3.5" ry="3" fill="url(#nos-yellow)" stroke="#9a6a00" stroke-width="1.4"/>`,
    small: `<ellipse cx="16" cy="26.5" rx="4" ry="3.5" fill="#ffd83a" stroke="#8a5e00" stroke-width="1.9"/><path d="M16 2.5c6.5 0 8.8 5 8.8 10.5 0 5.5 1.7 8.5 4 11H3.2c2.3-2.5 4-5.5 4-11C7.2 7.5 9.5 2.5 16 2.5z" fill="url(#nos-yellow)" stroke="#8a5e00" stroke-width="1.9" stroke-linejoin="round"/>`,
  },
  Rss: {
    svg: `<rect x="3" y="3" width="26" height="26" rx="4" fill="url(#nos-orange)" stroke="#a84304" stroke-width="1.4"/><circle cx="10" cy="22" r="2.7" fill="#fff"/><path d="M7.5 14.5a10 10 0 0 1 10 10M7.5 8.5a16 16 0 0 1 16 16" fill="none" stroke="#fff" stroke-width="3"/>`,
    small: `<rect x="2" y="2" width="28" height="28" rx="4" fill="url(#nos-orange)" stroke="#a84304" stroke-width="1.9"/><circle cx="9.7" cy="22.3" r="3.2" fill="#fff"/><path d="M6.5 14.5a11 11 0 0 1 11 11M6.5 7.5a18 18 0 0 1 18 18" fill="none" stroke="#fff" stroke-width="3.6"/>`,
  },
  Gauge: {
    svg: `<rect x="1.5" y="2" width="29" height="27" rx="2.5" fill="url(#nos-metal)" stroke="#3b4660" stroke-width="1.4"/><rect x="4" y="4.5" width="24" height="22" fill="#031203" stroke="#1c2436"/>${bars([[6.6, DIM, DIM], [10.4, DIM, LIT], [14.2, LIT, LIT], [18, LIT, LIT], [21.8, LIT, LIT]], 8, 2.6)}`,
    small: `<rect x="1.5" y="2" width="29" height="28" rx="2" fill="url(#nos-metal)" stroke="#3b4660" stroke-width="1.9"/><rect x="4.5" y="5" width="23" height="22" fill="#031203"/>${bars([[7, DIM, DIM], [11.8, DIM, LIT], [16.6, LIT, LIT], [21.4, LIT, LIT]], 8.4, 3.4)}`,
  },
  Command: {
    svg: `<rect x="1.5" y="3" width="29" height="26" rx="2" fill="#e9eef8" stroke="#1b2f6b" stroke-width="1.4"/><rect x="2.5" y="4" width="27" height="5.5" fill="url(#nos-blue)"/><rect x="24.5" y="5" width="3.5" height="3.5" fill="#ef4a30" stroke="#fff" stroke-width=".7"/><rect x="3.5" y="10" width="25" height="17.5" fill="#000"/><path d="M12.5 14.5a3.7 3.7 0 1 0 0 5.5" fill="none" stroke="#fff" stroke-width="2"/><path d="M15 15.2v1.9M15 19v1.9M18 13.5l4 8.5M20.5 25h5.5" fill="none" stroke="#fff" stroke-width="2"/>`,
    small: `<rect x="1.5" y="3" width="29" height="26" rx="1" fill="#000" stroke="#1b2f6b" stroke-width="2"/><path d="M2.5 4h27v6h-27z" fill="#2f6fe0"/><path d="M24.5 5h3.5v3.5h-3.5z" fill="#ff5a3e"/><path d="M12.5 15.2a4.3 4.3 0 1 0 0 7" fill="none" stroke="#fff" stroke-width="2.8"/><path d="M15.8 14.5h2.6v2.8h-2.6zM15.8 20.5h2.6v2.8h-2.6z" fill="#fff"/><path d="M21 13l5 11.5" stroke="#fff" stroke-width="2.8"/>`,
  },
};
