import { describe, expect, it, vi } from "vitest";
import { copyEquivalentCommand } from "./ipc";

// A command saved before 2.0 can still hold a proxy password or cookies, so the copy always
// takes the text the backend masked again, never the saved one.
describe("copyEquivalentCommand", () => {
  it("copies the command the backend masked, by id", async () => {
    const read = vi.fn(async () => "yt-dlp --proxy http://***@host:8080 URL");
    const write = vi.fn(async () => {});
    await copyEquivalentCommand("job-1", write, read);
    expect(read).toHaveBeenCalledWith("job-1");
    expect(write).toHaveBeenCalledWith("yt-dlp --proxy http://***@host:8080 URL");
  });

  it("copies nothing and fails when the backend has no command", async () => {
    const read = vi.fn(async () => {
      throw new Error("not available");
    });
    const write = vi.fn(async () => {});
    await expect(copyEquivalentCommand("job-1", write, read)).rejects.toThrow();
    expect(write).not.toHaveBeenCalled();
  });

  it("does not copy an empty command", async () => {
    const write = vi.fn(async () => {});
    await expect(copyEquivalentCommand("job-1", write, async () => "")).rejects.toThrow();
    expect(write).not.toHaveBeenCalled();
  });
});
