import { describe, expect, it } from "vitest";

import { CHANGES, problems, question } from "./runQuestion";

const check = (task: string, rest = {}) => ({ task, preview: [], problems: [], ...rest });

describe("the question before a run", () => {
  it("lists each step's files and warns if any changes models", () => {
    const asked = question([check("report", { files: "6 files" }), check("sync", { changes_models: true })]);
    expect(asked.warning).toBe(CHANGES);
    expect(asked.items).toEqual([
      { text: "report: 6 files", changes: false }, { text: "sync: files not known", changes: true }]);
    expect(question([check("report")]).warning).toBeUndefined();
  });

  it("lists what stops it", () => {
    expect(problems([check("a"), check("b", { problems: ["no files"] })])).toEqual(["2. b: no files"]);
  });
});
