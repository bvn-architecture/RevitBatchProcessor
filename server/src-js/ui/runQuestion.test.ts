import { describe as group, expect, it } from "vitest";

import { describe, problems } from "./runQuestion";

const check = (task: string, rest = {}) => ({ task, preview: [], problems: [], ...rest });

group("the question before a run", () => {
  it("says first whether models change, then each step's files", () => {
    const text = describe([check("report", { files: "6 files" }), check("sync", { changes_models: true })]);
    expect(text).toBe("THIS CHANGES MODELS: files are saved, synchronised or moved.\n"
      + "1. report: 6 files\n2. sync: files not known (changes models)");
    expect(describe([check("report")])).toContain("No step is marked");
  });

  it("lists what stops it", () => {
    expect(problems([check("a"), check("b", { problems: ["no files"] })])).toEqual(["2. b: no files"]);
  });
});
