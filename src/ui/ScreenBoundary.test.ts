import { expect, it } from "vitest";
import { failedComponent, safeErrorText } from "./ScreenBoundary";

it("keeps paths and links out of the recorded error", () => {
  const text = safeErrorText(
    new TypeError("Cannot read C:\\Users\\leo\\Vídeos\\a.mp4 or /home/leo/b.mp3 from https://x.test/a?b=1 and \\\\nas\\share\\c"),
  );
  expect(text).toBe("TypeError: Cannot read <path> or <path> from <link> and <path>");
  expect(safeErrorText("plain")).toBe("plain");
  expect(safeErrorText("x".repeat(400))).toHaveLength(300);
});

it("names the component that failed", () => {
  expect(failedComponent("\n    at QueueTab (http://localhost/src/QueueTab.tsx:10:3)\n    at App")).toBe("QueueTab");
  expect(failedComponent("\n    in Studio\n    in div")).toBe("Studio");
  expect(failedComponent(undefined)).toBe("");
});
