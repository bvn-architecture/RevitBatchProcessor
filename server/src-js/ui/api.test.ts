import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { send, takeTokenFromAddress } from "./api";

vi.mock("./dialog", () => ({ ask: async () => null })); // the person says no

// Node's own localStorage hides the one of the test's browser
beforeEach(() => {
  const kept = new Map<string, string>();
  vi.stubGlobal("localStorage", {
    getItem: (key: string) => kept.get(key) ?? null,
    setItem: (key: string, value: string) => void kept.set(key, value),
    removeItem: (key: string) => void kept.delete(key),
  });
});
afterEach(() => {
  vi.unstubAllGlobals();
});

describe("the token", () => {
  it("is taken from the address and sent", async () => {
    location.hash = "#secret";
    takeTokenFromAddress();
    expect(location.hash).toBe("");
    const fetch = vi.fn(async () => new Response("{}"));
    vi.stubGlobal("fetch", fetch);
    await send("POST", "/api/x", { a: 1 });
    expect(fetch).toHaveBeenCalledWith("/api/x", {
      method: "POST", body: '{"a":1}',
      headers: { Authorization: "Bearer secret", "Content-Type": "application/json" },
    });
  });

  it("is forgotten when refused", async () => {
    localStorage.setItem("token", "old");
    vi.stubGlobal("fetch", async () => new Response("", { status: 401 }));
    expect(await send("POST", "/api/x")).toEqual({ ok: false, error: "The access token was not accepted." });
    expect(localStorage.getItem("token")).toBeNull();
  });

  it("is asked for, and nothing is sent without it", async () => {
    const fetch = vi.fn();
    vi.stubGlobal("fetch", fetch);
    expect(await send("POST", "/api/x")).toBeNull();
    expect(fetch).not.toHaveBeenCalled();
  });
});
