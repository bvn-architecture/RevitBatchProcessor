import { describe, expect, it } from "vitest";

import { CHANGES, doubled, problems, question } from "./runQuestion";

const check = (task: string, rest = {}) => ({ task, preview: [], problems: [], ...rest });

describe("the question before a run", () => {
  it("lists each step's files and warns if any changes models", () => {
    const asked = question([check("report", { files: "6 files" }), check("sync", { changes_models: true })]);
    expect(asked.warning).toBe(CHANGES);
    expect(asked.items.map((i) => [i.text, i.changes])).toEqual([
      ["report: 6 files", false], ["sync: files not known", true]]);
    expect(question([check("report")]).warning).toBeUndefined();
  });

  it("lists what stops it", () => {
    expect(problems([check("a"), check("b", { problems: ["no files"] })])).toEqual(["2. b: no files"]);
  });

  it("gives the file names, and how many are left out", () => {
    const [item] = question([check("a", { files: "3 files", preview: ["x.rvt", "y.rvt"] })]).items;
    expect([item!.files, item!.more]).toEqual([["x.rvt", "y.rvt"], 1]);
    expect(question([check("a", { files: "chosen by a script" })]).items[0]!.more).toBe(0);
  });

  it("says what is queued or running already, on this project only", () => {
    const runs = [{ task: "house: report" }, { task: "other: sync" }];
    expect(doubled(runs, "house", ["report", "sync", "report"])).toBe(
      "ALREADY queued or running on this project: report.");
    expect(doubled(runs, "house", ["sync"])).toBe("");
    expect(question([check("report")], undefined, "ALREADY.").warning).toBe("ALREADY.");
  });
});
