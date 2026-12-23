import { describe, expect, it } from "vitest";
import { dropBefore, moved } from "./reorder";

describe("dropBefore", () => {
  const rows = [
    { id: "a", top: 0, height: 100 },
    { id: "b", top: 108, height: 40 },
    { id: "c", top: 156, height: 100 },
  ];
  it("lands before the first row whose middle is below the pointer", () => {
    expect(dropBefore(rows, -20)).toBe("a");
    expect(dropBefore(rows, 49)).toBe("a");
    expect(dropBefore(rows, 51)).toBe("b");
    expect(dropBefore(rows, 127)).toBe("b");
    expect(dropBefore(rows, 129)).toBe("c");
  });
  it("lands at the end past the last middle, and in an empty list", () => {
    expect(dropBefore(rows, 207)).toBeNull();
    expect(dropBefore([], 10)).toBeNull();
  });
});

describe("moved", () => {
  // "x" is downloading and "y" is done: they are in the same list, and only the waiting ones move.
  const ids = ["x", "a", "b", "c", "y"];
  const waiting = ["a", "b", "c"];
  it("moves up, down and to the end of the waiting ones", () => {
    expect(moved(ids, waiting, "c", "a")).toEqual(["x", "c", "a", "b", "y"]);
    expect(moved(ids, waiting, "a", "c")).toEqual(["x", "b", "a", "c", "y"]);
    expect(moved(ids, waiting, "a", null)).toEqual(["x", "b", "c", "a", "y"]);
  });
  it("says nothing changes when it lands where it was", () => {
    expect(moved(ids, waiting, "b", "b")).toBeNull();
    expect(moved(ids, waiting, "b", "c")).toBeNull();
    expect(moved(ids, waiting, "c", null)).toBeNull();
    expect(moved(["a"], ["a"], "a", null)).toBeNull();
  });
  it("gives up when the job started, or the row it would land before is gone", () => {
    expect(moved(ids, ["b", "c"], "a", "c")).toBeNull();
    expect(moved(ids, waiting, "a", "gone")).toBeNull();
  });
});
