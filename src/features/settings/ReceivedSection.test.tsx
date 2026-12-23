import { describe, expect, it } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { Smartphone } from "../../ui/icons";
import { fallbackSettings } from "../../lib/ipc";
import { phoneDownloadMode, phoneDownloadPatch, ReceivedSection } from "./ReceivedSection";

describe("downloads asked from the phone", () => {
  it("go straight to the queue by default, also when the setting is missing", () => {
    expect(fallbackSettings().phone_downloads_review).toBe(false);
    expect(phoneDownloadMode(fallbackSettings())).toBe("direct");
    expect(phoneDownloadMode({})).toBe("direct");
    expect(phoneDownloadMode({ phone_downloads_review: true })).toBe("review");
  });

  it("save the choice as the setting", () => {
    expect(phoneDownloadPatch("review")).toEqual({ phone_downloads_review: true });
    expect(phoneDownloadPatch("direct")).toEqual({ phone_downloads_review: false });
  });

  // The test runner's language (Node) is English.
  it("are a two-way choice in the Phone section, above the received files", () => {
    const html = renderToStaticMarkup(<ReceivedSection />);
    expect(html).toContain(">Phone</h2>");
    expect(html).toContain('role="radiogroup" class="ui-seg" aria-label="Downloads asked from the phone"');
    expect(html).toMatch(/aria-checked="true"[^>]*>(<span[^>]*><\/span>)?Straight to the queue</);
    expect(html).toMatch(/aria-checked="false"[^>]*>Ask for approval on the computer</);
    expect(html).toContain("File transfers still ask for permission.");
    expect(html.indexOf("Downloads asked from the phone</h3>")).toBeLessThan(html.indexOf("Received files</h3>"));
    expect(ReceivedSection.icon).toBe(Smartphone);
  });
});
