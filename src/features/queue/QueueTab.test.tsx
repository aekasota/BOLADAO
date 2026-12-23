import React from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { PresenceContext } from "motion/react";
import type { Job } from "../../lib/ipc";
import { useQueueStore } from "../../stores/queueStore";

// Stands in for the long list and tells whether its rows would hold the page they are on.
vi.mock("../../ui/Windowed", () => ({
  Windowed: () => <p>{React.useContext(PresenceContext) ? "holds the page" : "lets the page go"}</p>,
}));

import { QueueTab } from "./QueueTab";

const done = (n: number) =>
  Array.from({ length: n }, (_, i) => ({
    id: `j${i}`,
    state: "done",
    created_at: "2026-12-23T10:00:00Z",
    finished_at: "2026-12-23T10:01:00Z",
    outputs: [],
    progress: { pct: 1 },
  })) as unknown as Job[];

const page = { id: "page", isPresent: true, register: () => () => {}, onExitComplete: () => {} };

describe("leaving the Queue", () => {
  const first = useQueueStore.getInitialState();
  afterEach(() => {
    first.jobs = [];
  });

  // Rows with an exit animation kept the old page over the new one for almost a second.
  it("does not wait for the rows of a long list", () => {
    // A static render reads the store's first state.
    first.jobs = done(30);
    const html = renderToStaticMarkup(
      <PresenceContext.Provider value={page}>
        <QueueTab />
      </PresenceContext.Provider>,
    );
    expect(html).toContain("lets the page go");
    expect(html).not.toContain("holds the page");
  });
});
