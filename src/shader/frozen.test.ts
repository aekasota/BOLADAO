import { expect, it } from "vitest";
import { shaderFrozen } from "./OpArtCanvas";

// The React side (theme, uniforms, stage redraws) and the frame loop must agree on when the
// shader stands still. They disagreed on the system preference: the loop stopped, the React side
// thought it was running, and a theme change never asked for a new frame (Ácido showed Sangue).
it("stands still for the app setting, the system preference or Game Mode, alike", () => {
  expect(shaderFrozen(false, false, false)).toBe(false);
  expect(shaderFrozen(true, false, false)).toBe(true);
  expect(shaderFrozen(false, true, false)).toBe(true);
  expect(shaderFrozen(false, false, true)).toBe(true);
});
