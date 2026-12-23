import { expect, it, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";

// Only the app loads the settings: the background of these two screens must not wait for them.
vi.mock("../../shader/OpArtCanvas", () => ({ OpArtCanvas: ({ own }: { own?: boolean }) => <canvas data-own={String(!!own)} /> }));

import { TooltipProvider } from "../../ui/Primitives";
import { InstallerView } from "./InstallerView";

it.each([{ mode: "installer" as const }, { mode: "uninstaller" as const, target_dir: "C:\\Boladão" }])("draws the background without the settings: $mode", (launchMode) => {
  const html = renderToStaticMarkup(<TooltipProvider><InstallerView launchMode={launchMode} /></TooltipProvider>);
  expect(html).toContain('<canvas data-own="true"');
});
