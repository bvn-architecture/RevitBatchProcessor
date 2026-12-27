import { describe, expect, it } from "vitest";

import { statusUrl } from "./filter";

describe("statusUrl", () => {
  const start = new Date(2026, 11, 31).getTime();
  const next = new Date(2027, 0, 1).getTime();

  it("asks for everything without a day", () => {
    expect(statusUrl("on", "")).toBe("/api/status");
  });

  it("asks for the day itself", () => {
    expect(statusUrl("on", "2026-12-31")).toBe(`/api/status?since=${start}&until=${next}`);
  });

  it("asks for a state, with or without a day", () => {
    expect(statusUrl("on", "", "failed")).toBe("/api/status?state=failed");
    expect(statusUrl("before", "2026-12-31", "error")).toBe(`/api/status?state=error&until=${start}`);
  });

  it("leaves the day out before and after it", () => {
    expect(statusUrl("after", "2026-12-31")).toBe(`/api/status?since=${next}`);
    expect(statusUrl("before", "2026-12-31")).toBe(`/api/status?until=${start}`);
  });
});
