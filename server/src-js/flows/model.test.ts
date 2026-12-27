import { describe, expect, it } from "vitest";

import { type Block, changed, gatherer, insert, matching, move, saved } from "./model";

const block = (name: string, more: Partial<Block> = {}): Block => ({
  name, uses_files: "families", worksets: "close_all", instances: 1, per_file_s: 60,
  needs_values: [], settings: [], ...more,
});

describe("steps", () => {
  it("holds a task once", () => {
    const steps = insert(insert([], "a", 0), "b", 0);
    expect(steps.map((s) => s.task)).toEqual(["b", "a"]);
    expect(insert(steps, "a", 0)).toBe(steps);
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
