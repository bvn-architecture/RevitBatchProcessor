import { describe, expect, it } from "vitest";

import { type Block, changed, earlier, gatherer, insert, matching, move, saved, unsaved } from "./model";

const block = (name: string, more: Partial<Block> = {}): Block => ({
  name, uses_files: "families", worksets: "close_all", instances: 1, per_file_s: 60,
  needs_values: [], settings: [], ...more,
});

describe("steps", () => {
  it("may hold a task twice, and tells the two apart", () => {
    const steps = insert(insert(insert([], "a", 0), "b", 1), "a", 2);
    expect(steps.map((s) => s.task)).toEqual(["a", "b", "a"]);
    expect(new Set(steps.map((s) => s.key)).size).toBe(3);
    expect(saved(steps[0]!)).toEqual({ task: "a" });
    expect([earlier(steps, "a", 2), earlier(steps, "a", 3), earlier(steps, "a", 0)]).toEqual([0, 2, -1]);
  });

  it("moves within the flow only", () => {
    const steps = [{ task: "a" }, { task: "b" }];
    expect(move(steps, 1, 0).map((s) => s.task)).toEqual(["b", "a"]);
    expect(move(steps, 0, 2)).toBe(steps);
  });

  it("saves without what is only for running", () => {
    expect(saved({ task: "a", off: true, instances: null, per_file_s: 5 })).toEqual({ task: "a", per_file_s: 5 });
    const flow = { name: "f", saved: true, steps: [{ task: "a" }] };
    expect(changed(flow, "f ", [{ task: "a", off: true }])).toBe(false);
    expect(changed(flow, "g", [{ task: "a" }])).toBe(true);
    expect(changed(null, "f", [])).toBe(true);
  });

  it("has nothing to lose on an empty new flow", () => {
    expect(unsaved(null, "", [])).toBe(false);
    expect(unsaved(null, "", [{ task: "a" }])).toBe(true);
    expect(unsaved({ name: "f", saved: true, steps: [{ task: "a" }] }, "f", [])).toBe(true);
    expect(unsaved({ name: "f", saved: true, steps: [{ task: "a" }] }, "f", [{ task: "a" }])).toBe(false);
  });

  it("finds the earlier step which gathers a block's files, if it is on", () => {
    const blocks = [block("gather", { provides_files: "families" }), block("use")];
    expect(gatherer(blocks, [{ task: "gather" }, { task: "use" }], blocks[1]!, 1)).toBe(0);
    expect(gatherer(blocks, [{ task: "gather", off: true }, { task: "use" }], blocks[1]!, 1)).toBe(-1);
  });

  it("searches names, titles and descriptions", () => {
    const blocks = [block("a", { title: "Export" }), block("b", { description: "reports" })];
    expect(matching(blocks, " EXPORT ").map((b) => b.name)).toEqual(["a"]);
    expect(matching(blocks, "report").map((b) => b.name)).toEqual(["b"]);
  });
});
