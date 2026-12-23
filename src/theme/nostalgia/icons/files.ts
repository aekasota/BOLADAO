import type { Drawing } from "../active";

const PAGE = `<path d="M6 2h14l7 7v21H6z" fill="url(#nos-paper)" stroke="#6d7fa3"/><path d="M20 2v7h7z" fill="#dbe4f4" stroke="#6d7fa3" stroke-linejoin="round"/>`;
const PAGE_SMALL = `<path d="M4.5 2H19l7.5 7.5V30h-22z" fill="url(#nos-paper)" stroke="#6d7fa3" stroke-width="1.7" stroke-linejoin="round"/><path d="M19 2v7.5h7.5z" fill="#c9d6ee" stroke="#6d7fa3" stroke-width="1.7" stroke-linejoin="round"/>`;
const PLUS = `<path d="M20.5 15.5h5.5v5h5v5.5h-5v5h-5.5v-5h-5v-5.5h5z" fill="url(#nos-green)" stroke="#17650e" stroke-width="1.2" stroke-linejoin="round"/><path d="M21.7 16.9h3M16.9 21.9h3.6" stroke="#e4ffd6" stroke-linecap="round" opacity=".8"/>`;
const PLUS_SMALL = `<path d="M19.5 14h6v5.5H31v6h-5.5V31h-6v-5.5H14v-6h5.5z" fill="url(#nos-green)" stroke="#17650e" stroke-width="1.7" stroke-linejoin="round"/>`;

const GEAR =
  "M13.4 5.7L13.7 2.2L18.3 2.2L18.6 5.7L21.5 6.9L24.1 4.6L27.4 7.9L25.1 10.5L26.3 13.4L29.8 13.7L29.8 18.3L26.3 18.6L25.1 21.5L27.4 24.1L24.1 27.4L21.5 25.1L18.6 26.3L18.3 29.8L13.7 29.8L13.4 26.3L10.5 25.1L7.9 27.4L4.6 24.1L6.9 21.5L5.7 18.6L2.2 18.3L2.2 13.7L5.7 13.4L6.9 10.5L4.6 7.9L7.9 4.6L10.5 6.9z";
const GEAR_SMALL =
  "M13.6 6.3L13.3 1.4L18.7 1.4L18.4 6.3L21.2 7.4L24.4 3.8L28.2 7.6L24.6 10.8L25.7 13.6L30.6 13.3L30.6 18.7L25.7 18.4L24.6 21.2L28.2 24.4L24.4 28.2L21.2 24.6L18.4 25.7L18.7 30.6L13.3 30.6L13.6 25.7L10.8 24.6L7.6 28.2L3.8 24.4L7.4 21.2L6.3 18.4L1.4 18.7L1.4 13.3L6.3 13.6L7.4 10.8L3.8 7.6L7.6 3.8L10.8 7.4z";

const clock = (hands: string): Drawing => ({
  svg: `<circle cx="16" cy="16" r="13.5" fill="url(#nos-blue)" stroke="#0e2b72"/><circle cx="16" cy="16" r="10" fill="url(#nos-lens)" stroke="#0e2b72" stroke-width=".8"/><path d="M16 7.3v2M16 22.7v2M7.3 16h2M22.7 16h2" stroke="#5b6f93" stroke-width="1.6"/><path d="${hands}" fill="none" stroke="#1b2540" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/><path d="M5.6 12.5Q7.5 6 14 4.7" fill="none" stroke="#dceaff" stroke-width="1.3" stroke-linecap="round" opacity=".85"/>`,
  small: `<circle cx="16" cy="16" r="13.5" fill="url(#nos-blue)" stroke="#0e2b72" stroke-width="1.7"/><circle cx="16" cy="16" r="9.6" fill="#fff"/><path d="${hands}" fill="none" stroke="#1b2540" stroke-width="3" stroke-linecap="round" stroke-linejoin="round"/>`,
});

/** Coloured objects, drawn like `base.ts`: lit from the top left, outlined in their own darker colour. */
export const FILES: Record<string, Drawing> = {
  Archive: {
    svg: `<path d="M2.5 8Q2.5 5.5 5 5.5h6.5l3 3H27q2.5 0 2.5 2.5v3h-27z" fill="url(#nos-gold-back)" stroke="#9c6b0c"/><path d="M2.5 11.5h27V26q0 1.5-1.5 1.5H4q-1.5 0-1.5-1.5z" fill="url(#nos-gold)" stroke="#b27c10"/><path d="M3.7 12.7h24.6" stroke="#fffbe2"/><path d="M16.5 12h6v15h-6z" fill="#fff"/><path d="M16.5 12v15M22.5 12v15" stroke="#b27c10" stroke-width=".8"/><path d="M17.3 13.2h2.6M19.1 14.8h2.6M17.3 16.4h2.6M19.1 18h2.6M17.3 19.6h2.6M19.1 26h2.6" stroke="#4a5470" stroke-width="1"/><rect x="17.7" y="19.7" width="3.6" height="5.6" rx="1.2" fill="url(#nos-metal)" stroke="#3b4660" stroke-width=".9"/><path d="M19.5 22.6v1.2" stroke="#3b4660" stroke-width="1.1" stroke-linecap="round"/>`,
    small: `<path d="M2 8q0-3 3-3h6.5l3 3H27q3 0 3 3v4H2z" fill="url(#nos-gold-back)" stroke="#8f6206" stroke-width="1.7"/><path d="M2 11.5h28V26q0 2-2 2H4q-2 0-2-2z" fill="url(#nos-gold)" stroke="#a06f0a" stroke-width="1.7"/><path d="M15.5 12.3h7.5v15h-7.5z" fill="#fff"/><path d="M19.25 12.3v15" stroke="#4a5470" stroke-width="5" stroke-dasharray="2 2"/>`,
  },
  CalendarDays: {
    svg: `<rect x="3.5" y="5.5" width="25" height="24" rx="1.5" fill="url(#nos-paper)" stroke="#6d7fa3"/><path d="M3.5 12V7Q3.5 5.5 5 5.5h22q1.5 0 1.5 1.5v5z" fill="url(#nos-red)" stroke="#8c1206"/><path d="M8.5 2.5h2.5v6H8.5zM21 2.5h2.5v6H21z" fill="url(#nos-metal)" stroke="#3b4660" stroke-width=".9"/><path d="M7 15h3.6v3H7zM12 15h3.6v3H12zM17 15h3.6v3H17zM22 15h3.6v3H22zM7 19.5h3.6v3H7zM12 19.5h3.6v3H12zM22 19.5h3.6v3H22zM7 24h3.6v3H7zM12 24h3.6v3H12zM17 24h3.6v3H17z" fill="#7f9bd0"/><rect x="16.6" y="19.1" width="4.4" height="3.8" fill="#e6331b"/>`,
    small: `<rect x="3" y="5" width="26" height="25" rx="1.5" fill="#fff" stroke="#6d7fa3" stroke-width="1.7"/><path d="M3 13V6.5Q3 5 4.5 5h23Q29 5 29 6.5V13z" fill="url(#nos-red)" stroke="#8c1206" stroke-width="1.7"/><path d="M10 2v6M22 2v6" stroke="#3b4660" stroke-width="3.2"/><path d="M7 16h4.5v4.5H7zM13.75 16h4.5v4.5h-4.5zM20.5 16H25v4.5h-4.5zM7 23h4.5v4.5H7zM20.5 23H25v4.5h-4.5z" fill="#6f8fd0"/><path d="M13.75 23h4.5v4.5h-4.5z" fill="#e6331b"/>`,
  },
  CircleHelp: {
    svg: `<circle cx="16" cy="16" r="13.5" fill="url(#nos-ball)" stroke="#0e2b72"/><circle cx="16" cy="16" r="12.2" fill="none" stroke="#fff" stroke-width="1.1" opacity=".55"/><path d="M11.3 12.3q.2-4.8 5-4.8 4.7 0 4.7 4.2 0 2.5-2.6 4.1-2 1.2-2 3.4" fill="none" stroke="#fff" stroke-width="3.2"/><circle cx="16.4" cy="23.5" r="2" fill="#fff"/>`,
    small: `<circle cx="16" cy="16" r="14" fill="url(#nos-ball)" stroke="#0e2b72" stroke-width="1.7"/><path d="M10.5 12.5q.2-5.5 5.7-5.5 5.3 0 5.3 4.7 0 2.8-2.9 4.5-2.2 1.3-2.2 3.3" fill="none" stroke="#fff" stroke-width="4"/><circle cx="16.3" cy="24.3" r="2.4" fill="#fff"/>`,
  },
  ClipboardPaste: {
    svg: `<rect x="3.5" y="4.5" width="20" height="24.5" rx="2" fill="url(#nos-wood)" stroke="#6b3b0d"/><path d="M4.7 27.5V7Q4.7 5.7 6 5.7h16" fill="none" stroke="#ffe3b8" opacity=".85"/><path d="M7 8h13v19H7z" fill="#5a3008" opacity=".18"/><path d="M8.5 8.5V6.5Q8.5 5 10 5h1q.3-3 2.5-3t2.5 3h1q1.5 0 1.5 1.5v2z" fill="url(#nos-metal)" stroke="#3b4660"/><path d="M12 12.5h11.5L29 18v12.5H12z" fill="url(#nos-paper)" stroke="#6d7fa3"/><path d="M23.5 12.5V18H29z" fill="#dbe4f4" stroke="#6d7fa3" stroke-linejoin="round"/><path d="M15 17.5h6M15 21h11M15 24.5h11M15 28h7" stroke="#7f9bd0" stroke-width="1.5"/>`,
    small: `<rect x="2.5" y="4.5" width="21" height="25" rx="2" fill="url(#nos-wood)" stroke="#6b3b0d" stroke-width="1.7"/><path d="M8 9V6q0-1 1-1h2q.3-3 2-3t2 3h2q1 0 1 1v3z" fill="url(#nos-metal)" stroke="#3b4660" stroke-width="1.7"/><path d="M12 13h12l6 6v12H12z" fill="#fff" stroke="#5d719b" stroke-width="1.7"/><path d="M15.5 18h6M15.5 22.3h11M15.5 26.6h11" stroke="#6f8fd0" stroke-width="2"/>`,
  },
  Clock: clock("M16 9.8V16l4.3 3"),
  Clock3: clock("M16 9.8V16h5"),
  Cpu: {
    svg: `<path d="M9.5 2v28M13.8 2v28M18.2 2v28M22.5 2v28M2 9.5h28M2 13.8h28M2 18.2h28M2 22.5h28" stroke="#8f6206" stroke-width="2.6"/><path d="M9.5 2.5v27M13.8 2.5v27M18.2 2.5v27M22.5 2.5v27M2.5 9.5h27M2.5 13.8h27M2.5 18.2h27M2.5 22.5h27" stroke="#f5c84c" stroke-width="1.5"/><rect x="5.5" y="5.5" width="21" height="21" rx="1.5" fill="url(#nos-chip)" stroke="#1d2333"/><path d="M6.7 25V6.7H25" fill="none" stroke="#a9b6d2" opacity=".7"/><rect x="10" y="10" width="12" height="12" rx="1" fill="url(#nos-metal)" stroke="#1d2333"/><circle cx="8.3" cy="23.7" r="1" fill="#f5c84c"/>`,
    small: `<path d="M10 1.5v29M16 1.5v29M22 1.5v29M1.5 10h29M1.5 16h29M1.5 22h29" stroke="#d19a1c" stroke-width="3.2"/><rect x="5" y="5" width="22" height="22" rx="1.5" fill="url(#nos-chip)" stroke="#1d2333" stroke-width="1.7"/><rect x="10" y="10" width="12" height="12" fill="url(#nos-metal)"/>`,
  },
  Download: {
    svg: `<path d="M2.5 18.5h6l3 4.5h9l3-4.5h6V28q0 1.5-1.5 1.5H4q-1.5 0-1.5-1.5z" fill="url(#nos-metal)" stroke="#56627c" stroke-linejoin="round"/><path d="M5.5 26.5h14" stroke="#56627c" stroke-width="1.3"/><rect x="23" y="25.3" width="3.5" height="2.2" fill="#4cf02f" stroke="#17650e" stroke-width=".7"/><path d="M11.5 2h9v9.5h6L16 22.5 5.5 11.5h6z" fill="url(#nos-green)" stroke="#17650e" stroke-linejoin="round"/><path d="M12.7 11V3.2h6.6" fill="none" stroke="#e4ffd6" opacity=".8"/>`,
    small: `<path d="M2 19h5.5l4 5h9l4-5H30v9.5q0 1.5-1.5 1.5h-25Q2 30 2 28.5z" fill="url(#nos-metal)" stroke="#4a5670" stroke-width="1.7" stroke-linejoin="round"/><path d="M11 2h10v8.5h6.5L16 22 4.5 10.5H11z" fill="url(#nos-green)" stroke="#17650e" stroke-width="1.7" stroke-linejoin="round"/>`,
  },
  File: {
    svg: `${PAGE}<path d="M10 9h7M10 13h13M10 17h13M10 21h13M10 25h8" stroke="#7f9bd0" stroke-width="1.7"/>`,
    small: `${PAGE_SMALL}<path d="M8.5 13.5h14M8.5 18.5h14M8.5 23.5h9" stroke="#6f8fd0" stroke-width="2.2"/>`,
  },
  FileImage: {
    svg: `${PAGE}<rect x="9.5" y="12.5" width="14" height="13" fill="url(#nos-sky)" stroke="#1f4fb5"/><circle cx="19.8" cy="16" r="1.8" fill="#fff6b0"/><path d="M10 21.5q3.5-3.5 7-.5t6 .2V25H10z" fill="#4fa82a"/>`,
    small: `${PAGE_SMALL}<rect x="8" y="12.5" width="15.5" height="13.5" fill="url(#nos-sky)" stroke="#1f4fb5" stroke-width="1.7"/><path d="M8.9 20.5q4-3.5 7.5-.5t6.3.5v4.7H8.9z" fill="#4fa82a"/>`,
  },
  FileUp: {
    svg: `${PAGE}<path d="M10 9h7M10 13h12M10 17h6" stroke="#7f9bd0" stroke-width="1.7"/><path d="M22.5 14l8 8.5H26v8h-7v-8h-4.5z" fill="url(#nos-green)" stroke="#17650e" stroke-width="1.2" stroke-linejoin="round"/>`,
    small: `${PAGE_SMALL}<path d="M8.5 13h9" stroke="#6f8fd0" stroke-width="2.2"/><path d="M21.5 12.5L31 22h-5v8.5h-9V22h-5z" fill="url(#nos-green)" stroke="#17650e" stroke-width="1.7" stroke-linejoin="round"/>`,
  },
  Files: {
    svg: `<path d="M3.5 1.5h14V24h-14z" fill="#cfdbef" stroke="#6d7fa3"/><path d="M7 5h14v22.5H7z" fill="#e4ebf8" stroke="#6d7fa3"/><path d="M10.5 8.5h12l6 6v16h-18z" fill="url(#nos-paper)" stroke="#6d7fa3"/><path d="M22.5 8.5v6h6z" fill="#dbe4f4" stroke="#6d7fa3" stroke-linejoin="round"/><path d="M14 14h5.5M14 18h11M14 22h11M14 26h7" stroke="#7f9bd0" stroke-width="1.7"/>`,
    small: `<path d="M2.5 2h15v21h-15z" fill="#c3d1ea" stroke="#5d719b" stroke-width="1.7"/><path d="M9 8.5h13l7 7V30H9z" fill="#fff" stroke="#5d719b" stroke-width="1.7" stroke-linejoin="round"/><path d="M13 15.5h6M13 20h12M13 24.5h12" stroke="#6f8fd0" stroke-width="2.2"/>`,
  },
  Gamepad2: {
    svg: `<path d="M16 9.5V6q0-2.5 2.5-2.5H22" fill="none" stroke="#3b4660" stroke-width="1.8"/><path d="M9.5 9.5h13c4.5 0 6.5 4 7.6 9.5 1 5 .1 8.5-2.4 8.5-2.3 0-3.7-2.2-5.7-5H10c-2 2.8-3.4 5-5.7 5-2.5 0-3.4-3.5-2.4-8.5C3 13.5 5 9.5 9.5 9.5z" fill="url(#nos-metal)" stroke="#3b4660"/><path d="M8.2 12.3h3v2.6h2.6v3h-2.6v2.6h-3v-2.6H5.6v-3h2.6z" fill="#2c3550"/><circle cx="22.7" cy="13" r="1.7" fill="#ffd83a" stroke="#8f6206" stroke-width=".6"/><circle cx="26" cy="16.3" r="1.7" fill="#ef4a30" stroke="#8c1206" stroke-width=".6"/><circle cx="22.7" cy="19.6" r="1.7" fill="#4cc22f" stroke="#17650e" stroke-width=".6"/><circle cx="19.4" cy="16.3" r="1.7" fill="#2f6fe0" stroke="#0e2b72" stroke-width=".6"/>`,
    small: `<path d="M9 7.5h14c4.5 0 6.5 4.5 7.5 10.5.8 5.5 0 9.5-3 9.5-2.5 0-4-2.5-6-5.5h-11c-2 3-3.5 5.5-6 5.5-3 0-3.8-4-3-9.5C2.5 12 4.5 7.5 9 7.5z" fill="url(#nos-metal)" stroke="#3b4660" stroke-width="1.7"/><path d="M9.5 10.5v9M5 15h9" stroke="#2c3550" stroke-width="3.4"/><circle cx="20.5" cy="17.5" r="2.5" fill="#2fae18"/><circle cx="25" cy="13" r="2.5" fill="#e6331b"/>`,
  },
  Globe: {
    svg: `<circle cx="16" cy="16" r="13.5" fill="url(#nos-ball)"/><path d="M5.3 9.2Q8.3 5 13.5 3.5l3.8.3 1.4 2.7-2.2 1.7 1.3 2-2.8 2.2-.9 3-1.8-1.4-1.7 1.2.8 2.2 2 .8-.9.9-3.3-1.8L7.5 13.5l-2.7-2zM14.7 18.5l3.5-.7 4.3 2.7.6 1.7-2.1 2.8-1.7 2.3-1.3 2-1.5-.5-.5-5-1.8-3zM21 4.2l3 1.6-2.3 2.7-1.5-2zM28.3 11l1 3.5-.2 4.6-2.3-.6-2.1-3 .9-3.2z" fill="url(#nos-green)" stroke="#2b7a18" stroke-width=".7" stroke-linejoin="round"/><ellipse cx="12" cy="8.5" rx="6.5" ry="3.8" fill="#fff" opacity=".35" transform="rotate(-28 12 8.5)"/><circle cx="16" cy="16" r="13.5" fill="none" stroke="#0e2b72"/>`,
    small: `<circle cx="16" cy="16" r="14" fill="url(#nos-ball)"/><path d="M6 8Q10 3.5 16.5 3l2 4-3 5-4 2 5.5 2 3 3.5-4 7-2.5 1.5-1.5-7-4-4.5zM24.5 6l4 5 1 5-1.5 5-3 2-1-5-2.5-3 .5-5z" fill="url(#nos-green)" stroke="#2b7a18" stroke-width=".8" stroke-linejoin="round"/><circle cx="16" cy="16" r="14" fill="none" stroke="#0e2b72" stroke-width="1.7"/>`,
  },
  HardDrive: {
    svg: `<path d="M7.5 7.5h17l5 11h-27z" fill="url(#nos-steel)" stroke="#56627c" stroke-linejoin="round"/><path d="M8.5 8.7h15" stroke="#fff"/><path d="M2.5 18.5h27V26q0 1.5-1.5 1.5H4q-1.5 0-1.5-1.5z" fill="url(#nos-metal)" stroke="#56627c" stroke-linejoin="round"/><path d="M3.5 19.5h25" stroke="#fff" opacity=".8"/><path d="M6 23.5h12" stroke="#56627c" stroke-width="1.5"/><rect x="22.5" y="22.3" width="4" height="2.5" fill="#4cf02f" stroke="#17650e" stroke-width=".8"/>`,
    small: `<path d="M7.5 6.5h17L30 17.5H2z" fill="url(#nos-steel)" stroke="#4a5670" stroke-width="1.7" stroke-linejoin="round"/><path d="M2 17.5h28v8.5q0 2-2 2H4q-2 0-2-2z" fill="url(#nos-metal)" stroke="#4a5670" stroke-width="1.7" stroke-linejoin="round"/><path d="M6 23h10" stroke="#4a5670" stroke-width="2"/><rect x="21.5" y="21" width="5" height="4" fill="#2fdc12"/>`,
  },
  ImagePlus: {
    svg: `<rect x="2" y="3.5" width="26" height="22" rx="1" fill="#fff" stroke="#6d7fa3"/><rect x="4.7" y="6.2" width="20.6" height="16.6" fill="url(#nos-sky)" stroke="#1f4fb5" stroke-width=".8"/><circle cx="19.5" cy="10.8" r="2.4" fill="#fff6b0"/><path d="M5.1 17q5-5 10-1t9.8 0v6.4H5.1z" fill="url(#nos-green)"/>${PLUS}`,
    small: `<rect x="1.5" y="3" width="26" height="22" fill="#fff" stroke="#5d719b" stroke-width="1.7"/><rect x="4.7" y="6.2" width="19.6" height="15.6" fill="url(#nos-sky)"/><path d="M4.7 16q5-5 10-1t9.6 0v6.8H4.7z" fill="#4fa82a"/>${PLUS_SMALL}`,
  },
  Inbox: {
    svg: `<path d="M7 9.5h18l4.5 9h-27z" fill="#24457f" stroke="#0e2b72" stroke-linejoin="round"/><path d="M8.5 3.5h15V22h-15z" fill="url(#nos-paper)" stroke="#6d7fa3"/><path d="M11.5 7.5h9M11.5 11h9M11.5 14.5h6" stroke="#7f9bd0" stroke-width="1.5"/><path d="M2.5 18.5h7.5l2.5 4h7l2.5-4h7.5V27q0 1.5-1.5 1.5H4q-1.5 0-1.5-1.5z" fill="url(#nos-blue)" stroke="#0e2b72" stroke-linejoin="round"/><path d="M3.7 19.7h5.6" stroke="#dceaff" opacity=".8"/>`,
    small: `<path d="M7 9h18l5 9H2z" fill="#24457f" stroke="#0e2b72" stroke-width="1.7" stroke-linejoin="round"/><path d="M8.5 3h15v19h-15z" fill="#fff" stroke="#5d719b" stroke-width="1.7"/><path d="M12 8h8M12 12.5h8" stroke="#6f8fd0" stroke-width="2.2"/><path d="M2 17.5h7.5l3 4.5h7l3-4.5H30v9q0 2-2 2H4q-2 0-2-2z" fill="url(#nos-blue)" stroke="#0e2b72" stroke-width="1.7" stroke-linejoin="round"/>`,
  },
  Info: {
    svg: `<path d="M16 2.5C8.3 2.5 2.5 7 2.5 13.3c0 5.9 4.7 10 11 10.7l6.5 6v-6.3c5.7-1.2 9.5-5.1 9.5-10.4C29.5 7 23.7 2.5 16 2.5z" fill="url(#nos-bubble)" stroke="#5f7da6" stroke-linejoin="round"/><circle cx="16" cy="7.7" r="2" fill="#1746c0"/><path d="M12.5 11h5.3v7.5h2v2.2h-7.3v-2.2h2v-5.3h-2z" fill="#1746c0"/>`,
    small: `<path d="M16 2C8 2 2 6.7 2 13.3c0 6 4.7 10.2 11 11l7 6.2v-6.5c6-1.3 10-5.3 10-10.7C30 6.7 24 2 16 2z" fill="url(#nos-bubble)" stroke="#4f6c97" stroke-width="1.7" stroke-linejoin="round"/><circle cx="16.2" cy="7.3" r="2.4" fill="#1746c0"/><path d="M12 10.8h6.5v7.7h2v2.7H12v-2.7h2.3v-5H12z" fill="#1746c0"/>`,
  },
  KeyRound: {
    svg: `<g transform="rotate(-45 16 16)"><path d="M17.2 13.5H-1.5L-4 16l2.5 2.5H1V22h3v-3.5h2.5V22h3v-3.5h7.7a7.3 7.3 0 1 0 0-5zM26 13.5a2.5 2.5 0 1 1 0 5 2.5 2.5 0 0 1 0-5z" fill="url(#nos-yellow)" stroke="#8f6206" stroke-linejoin="round"/><path d="M-1 14.7h18.5" stroke="#fffbe2" opacity=".9"/></g>`,
    small: `<g transform="rotate(-45 16 16)"><path d="M17.7 13H-.3l-3 3 2.5 3h2v3.5h4V19h3v3.5h4V19h5.5a8 8 0 1 0 0-6zM27.2 13.2a2.8 2.8 0 1 1 0 5.6 2.8 2.8 0 0 1 0-5.6z" fill="url(#nos-yellow)" stroke="#8f6206" stroke-width="1.7" stroke-linejoin="round"/></g>`,
  },
  Languages: {
    svg: `<rect x="1.5" y="1.5" width="18.5" height="18.5" rx="2" fill="url(#nos-blue)" stroke="#0e2b72"/><rect x="2.7" y="2.7" width="16.1" height="16.1" rx="1" fill="none" stroke="#fff" opacity=".45"/><path d="M4.8 16L8.8 5.3h1.4l4 10.7M6.3 12.5h6.4" fill="none" stroke="#fff" stroke-width="2.2"/><rect x="14" y="14" width="16.5" height="16.5" rx="2" fill="url(#nos-paper)" stroke="#6d7fa3"/><path d="M22.25 16v2.6M16.7 19.1h11.1M18.9 19.3q1.5 6.2 8.3 8.2M25.6 19.3q-1.5 6.2-8.3 8.2" fill="none" stroke="#c4210c" stroke-width="1.9"/>`,
    small: `<rect x="1.5" y="1.5" width="19" height="19" rx="1.5" fill="url(#nos-blue)" stroke="#0e2b72" stroke-width="1.7"/><path d="M4.3 16.5L8.3 5h1.4l4 11.5M6 12.5h6" fill="none" stroke="#fff" stroke-width="2.7"/><rect x="13" y="13" width="17.5" height="17.5" rx="1.5" fill="#fff" stroke="#5d719b" stroke-width="1.7"/><path d="M21.75 14.5v4M15.7 19h12.1M19 19.9l7.2 8M24.5 19.9l-7.2 8" fill="none" stroke="#c4210c" stroke-width="2.1"/>`,
  },
  Library: {
    svg: `<path d="M3 6h7v23.5H3z" fill="url(#nos-blue)" stroke="#0e2b72"/><path d="M10.5 3h7.5v26.5h-7.5z" fill="url(#nos-red)" stroke="#8c1206"/><path d="M18.7 7.8l6.5-1.8 5.7 21.5-6.5 1.8z" fill="url(#nos-green)" stroke="#17650e" stroke-linejoin="round"/><path d="M4.3 10h4.4M4.3 12.5h4.4M4.3 25.5h4.4M12 7.5h4.5M12 10h4.5M12 25h4.5" stroke="#ffe9a0" stroke-width="1.3"/><path d="M20.7 11.8l4.3-1.2M24.3 25l4.3-1.2" stroke="#ffe9a0" stroke-width="1.3"/><path d="M4.2 28V7.2M11.7 28V4.2" stroke="#fff" opacity=".55"/>`,
    small: `<path d="M2 6h8v24H2z" fill="url(#nos-blue)" stroke="#0e2b72" stroke-width="1.7"/><path d="M10 2.5h8.5V30H10z" fill="url(#nos-red)" stroke="#8c1206" stroke-width="1.7"/><path d="M18.5 8l7-2 5.5 21.5-7 2z" fill="url(#nos-green)" stroke="#17650e" stroke-width="1.7" stroke-linejoin="round"/><path d="M3 11.5h6M11 8.5h6.5M3 25h6M11 25h6.5" stroke="#ffe9a0" stroke-width="2.2"/>`,
  },
  // The dashed pair repeats the end of the upper link over the lower one, so the two weave.
  Link: {
    svg: `<g transform="rotate(-45 16 16)" fill="none"><rect x="13.9" y="11" width="17.6" height="10" rx="5" stroke="#3b4660" stroke-width="4.4"/><rect x="13.9" y="11" width="17.6" height="10" rx="5" stroke="url(#nos-steel)" stroke-width="2.6"/><rect x="0.5" y="11" width="17.6" height="10" rx="5" stroke="#3b4660" stroke-width="4.4"/><rect x="0.5" y="11" width="17.6" height="10" rx="5" stroke="url(#nos-steel)" stroke-width="2.6"/><rect x="13.9" y="11" width="17.6" height="10" rx="5" stroke="#3b4660" stroke-width="4.4" stroke-dasharray="1.2 39.3 6.2 0"/><rect x="13.9" y="11" width="17.6" height="10" rx="5" stroke="url(#nos-steel)" stroke-width="2.6" stroke-dasharray="1.6 38.6 6.5 0"/></g>`,
    small: `<g transform="rotate(-45 16 16)" fill="none"><rect x="13.4" y="10.5" width="18.6" height="11" rx="5.5" stroke="#34405c" stroke-width="5.2"/><rect x="13.4" y="10.5" width="18.6" height="11" rx="5.5" stroke="url(#nos-steel)" stroke-width="2.6"/><rect x="0" y="10.5" width="18.6" height="11" rx="5.5" stroke="#34405c" stroke-width="5.2"/><rect x="0" y="10.5" width="18.6" height="11" rx="5.5" stroke="url(#nos-steel)" stroke-width="2.6"/><rect x="13.4" y="10.5" width="18.6" height="11" rx="5.5" stroke="#34405c" stroke-width="5.2" stroke-dasharray="1.2 42.3 6.3 0"/><rect x="13.4" y="10.5" width="18.6" height="11" rx="5.5" stroke="url(#nos-steel)" stroke-width="2.6" stroke-dasharray="1.6 41.6 6.6 0"/></g>`,
  },
  // The queue: the first item is under way, the others wait. No sheet and no note, or it reads as a sound file.
  // The small one sits on the 18 px grid of the Commands list.
  ListMusic: {
    svg: `<path d="M2.5 2.5h7v7h-7z" fill="url(#nos-green)" stroke="#17650e" stroke-linejoin="round"/><path d="M2.5 12.5h7v7h-7z" fill="url(#nos-orange)" stroke="#a84304" stroke-linejoin="round"/><path d="M2.5 22.5h7v7h-7z" fill="url(#nos-blue)" stroke="#0e2b72" stroke-linejoin="round"/><path d="M4 3.7h4M4 13.7h4M4 23.7h4" stroke="#fff" opacity=".7"/><path d="M11.5 2.5h18v7h-18z" fill="url(#nos-paper)" stroke="#4f6390" stroke-linejoin="round"/><path d="M11.5 12.5h18v7h-18z" fill="url(#nos-paper)" stroke="#4f6390" stroke-linejoin="round"/><path d="M11.5 22.5h18v7h-18z" fill="url(#nos-paper)" stroke="#4f6390" stroke-linejoin="round"/><path d="M13 4h2v4h-2zM16 4h2v4h-2zM19 4h2v4h-2zM22 4h2v4h-2z" fill="#35b41c"/><path d="M13 4.5h2M16 4.5h2M19 4.5h2M22 4.5h2" stroke="#7fdc5e"/><path d="M14 16h12M14 26h8" stroke="#7f9bd0" stroke-width="2"/>`,
    small: `<path d="M2.67 0.89h7.11v7.11h-7.11z" fill="url(#nos-green)" stroke="#17650e" stroke-width="1.78" stroke-linejoin="round"/><path d="M2.67 11.56h7.11v7.11h-7.11z" fill="url(#nos-orange)" stroke="#a84304" stroke-width="1.78" stroke-linejoin="round"/><path d="M2.67 22.22h7.11v7.11h-7.11z" fill="url(#nos-blue)" stroke="#0e2b72" stroke-width="1.78" stroke-linejoin="round"/><path d="M13.33 0.89h16v7.11H13.33zM13.33 11.56h16v7.11H13.33zM13.33 22.22h16v7.11H13.33z" fill="#fff" stroke="#4f6390" stroke-width="1.78" stroke-linejoin="round"/><path d="M14.22 1.78h10.67v5.33h-10.67z" fill="#35b41c"/><path d="M16 15.11h10.67M16 25.78h7.11" stroke="#6f8fd0" stroke-width="1.78"/>`,
  },
  ListPlus: {
    svg: `${PAGE}<path d="M10 9h7M10 13h12M10 17h7M10 21h4" stroke="#7f9bd0" stroke-width="1.7"/>${PLUS}`,
    small: `${PAGE_SMALL}<path d="M8.5 12.5h9M8.5 17.5h4" stroke="#6f8fd0" stroke-width="2.2"/>${PLUS_SMALL}`,
  },
  AlertCircle: {
    svg: `<circle cx="16" cy="16" r="13.5" fill="url(#nos-stop)" stroke="#7a0f04"/><path d="M10.5 10.5l11 11M21.5 10.5l-11 11" stroke="#fff" stroke-width="3.8" stroke-linecap="round"/><path d="M5.5 13Q7 6.5 13.5 4.8" fill="none" stroke="#fff" stroke-width="1.4" stroke-linecap="round" opacity=".6"/>`,
    small: `<circle cx="16" cy="16" r="14" fill="url(#nos-stop)" stroke="#7a0f04" stroke-width="1.7"/><path d="M10.5 10.5l11 11M21.5 10.5l-11 11" stroke="#fff" stroke-width="4.4" stroke-linecap="round"/>`,
  },
  Activity: {
    svg: `<rect x="1.5" y="3" width="29" height="26" rx="2.5" fill="url(#nos-metal)" stroke="#3b4660"/><rect x="4" y="5.5" width="24" height="21" fill="#031203" stroke="#1c2436"/><path d="M4.5 10.7h23M4.5 16h23M4.5 21.3h23M10 6v20M16 6v20M22 6v20" stroke="#0b5a12"/><path d="M5 18.5h4l2.5-8.5 4 12.5 3.5-8 2 4h6" fill="none" stroke="#39ff2b" stroke-width="1.8" stroke-linejoin="round"/>`,
    small: `<rect x="1.5" y="3" width="29" height="26" rx="2" fill="url(#nos-metal)" stroke="#3b4660" stroke-width="1.7"/><rect x="4.5" y="6" width="23" height="20" fill="#031203"/><path d="M5 17.5h4l3-8 4.5 13 3.5-9 2 4h5.5" fill="none" stroke="#39ff2b" stroke-width="2.6" stroke-linejoin="round"/>`,
  },
  Settings: {
    svg: `<path d="${GEAR}" fill="url(#nos-metal)" stroke="#3b4660" stroke-linejoin="round"/><circle cx="16" cy="16" r="6" fill="url(#nos-blue)" stroke="#3b4660"/><circle cx="16" cy="16" r="2.5" fill="#fff" stroke="#0e2b72"/>`,
    small: `<path d="${GEAR_SMALL}" fill="url(#nos-steel)" stroke="#3b4660" stroke-width="1.7" stroke-linejoin="round"/><circle cx="16" cy="16" r="4.8" fill="url(#nos-blue)" stroke="#3b4660" stroke-width="1.7"/>`,
  },
  Palette: {
    svg: `<path d="M17 4C8.5 4 2 9.5 2 16.5S8 28 14.5 28c3 0 3.7-1.9 2.7-4-1.1-2.3.3-4.5 2.8-4.5h5c3.2 0 5.2-2 5.2-5C30.2 8.5 25 4 17 4z" fill="url(#nos-board)" stroke="#7a4a12"/><path d="M3.3 16.5C3.3 10.3 9.3 5.3 17 5.3c5 0 9 1.9 10.9 4.7" fill="none" stroke="#fff" opacity=".6"/><circle cx="8" cy="16.5" r="2.5" fill="#e6331b" stroke="#8c1206" stroke-width=".7"/><circle cx="11.7" cy="10.2" r="2.5" fill="#ffd83a" stroke="#9a6a00" stroke-width=".7"/><circle cx="18.7" cy="8.3" r="2.5" fill="#4cc22f" stroke="#17650e" stroke-width=".7"/><circle cx="24.8" cy="12.3" r="2.5" fill="#2f6fe0" stroke="#0e2b72" stroke-width=".7"/>`,
    small: `<path d="M17 3.5C8 3.5 1.5 9 1.5 16.5S7.5 29 14.5 29c3.5 0 4-2.3 3-4.5s.5-4.5 3-4.5h4.7c3.3 0 5.5-2.2 5.5-5.5C30.7 8 25.5 3.5 17 3.5z" fill="url(#nos-board)" stroke="#7a4a12" stroke-width="1.7"/><circle cx="8" cy="17.5" r="3" fill="#e6331b"/><circle cx="11.5" cy="10" r="3" fill="#ffc800"/><circle cx="19" cy="8.5" r="3" fill="#2fae18"/><circle cx="25" cy="13.5" r="3" fill="#2f6fe0"/>`,
  },
  Monitor: {
    svg: `<path d="M12 24h8l1.5 3.5h-11z" fill="#9aa6bb" stroke="#56627c"/><path d="M7.5 27.5h17q1 0 1 1v1.5h-19v-1.5q0-1 1-1z" fill="url(#nos-metal)" stroke="#56627c"/><rect x="2" y="3" width="28" height="21" rx="2.5" fill="url(#nos-steel)" stroke="#56627c"/><rect x="5" y="6" width="22" height="14.5" fill="url(#nos-screen)" stroke="#0e2b72"/><path d="M5.5 6.5h13L9 20H5.5z" fill="#fff" opacity=".22"/><rect x="24" y="21.7" width="2.5" height="1.3" fill="#2fae18"/>`,
    small: `<path d="M12 22h8v6h-8z" fill="#9aa6bb"/><path d="M7 26.7h18v3.5H7z" fill="#c3cddd" stroke="#3b4660" stroke-width="1.7" stroke-linejoin="round"/><rect x="2" y="2" width="28" height="20.5" rx="2" fill="url(#nos-steel)" stroke="#4a5670" stroke-width="1.7"/><rect x="5.5" y="5.5" width="21" height="13.5" fill="url(#nos-screen)"/>`,
  },
};
