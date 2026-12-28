import { describe, expect, it } from "vitest";

import { mistake, sourceOf, type TaskFile, toForm, toTask } from "./model";

const WHOLE: TaskFile = {
  title: "Walls",
  description: "Checks them",
  uses_files: "models",
  provides_files: null,
  settings: [{ name: "level", label: "Level", default: "1" }],
  needs_values: ["prefix", "code"],
  needs_output_of: ["gather"],
  changes_models: true,
  scripts: ["block/walls.py"],
  after: [],
  after_always: false,
  open: { worksets: "open_all", audit: true, mode: "detach" },
  timeouts: { per_file_s: 90, startup_s: 5 },
  on_failure: { retries: 2 },
  instances: 2,
  instance_stagger_s: 30,
};

describe("a block's form", () => {
  it("writes back what it read, shown or not", () => {
    expect(toTask(toForm(WHOLE, null), WHOLE)).toEqual(WHOLE);
  });

  it("names the file set as gathered or used", () => {
    const task = toTask({ ...toForm(WHOLE, null), gathers: true, fileSet: "walls" }, WHOLE);
    expect([task.provides_files, task.uses_files]).toEqual(["walls", ""]);
  });

  it("needs a script when new or copying again", () => {
    const form = toForm(WHOLE, null);
    expect(mistake(form, false)).toBeNull();
    expect(mistake(form, true)).not.toBeNull();
    expect(mistake({ ...form, copy: true }, false)).not.toBeNull();
    expect(mistake({ ...form, project: "house", script: "a.py" }, true)).toBeNull();
  });

  it("drops the after script of a gathering block", () => {
    const form = { ...toForm(WHOLE, { project: "p", script: "a.py", after: "b.py" }), gathers: true };
    expect(sourceOf(form)).toEqual({ project: "p", script: "a.py" });
  });
});
