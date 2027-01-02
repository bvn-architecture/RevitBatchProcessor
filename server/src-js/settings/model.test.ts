import { describe, expect, it } from "vitest";

import { emptyForm, fileRow, missing, mistake, type Project, type Task, toForm, toProject } from "./model";

const WHOLE: Project = {
  revit_version: 2026,
  root: "D:\\Projects\\House",
  output: "E:\\Output",
  files: {
    models: { list: ["01\\a.rvt", "01\\b.rvt"] },
    families: { folder: { path: "Library", recursive: true } },
    hosts: { script: "save/select.py" },
  },
  values: { prefix: "NWC", empty: "" },
  tasks: ["export"],
  chains: ["the-chain"],
};

describe("the form", () => {
  it("writes back every setting it read", () => {
    expect(toProject(toForm(WHOLE))).toEqual(WHOLE);
  });

  it("leaves out an output which is not given", () => {
    const form = { ...emptyForm(), root: "D:\\x" };
    expect("output" in toProject(form)).toBe(false);
  });

  it("refuses what would lose a row", () => {
    const form = { ...emptyForm(), root: "D:\\x" };
    expect(mistake(form)).toBeNull();
    expect(mistake({ ...form, files: [fileRow("a"), fileRow("a ")] })).toBe("There are two file sets called a.");
    expect(mistake({ ...form, values: [{ name: " ", value: "1" }] })).toBe("Every value needs a name.");
    expect(mistake({ ...form, revit_version: "" })).not.toBeNull();
  });
});

describe("missing", () => {
  const task = (name: string, more: Partial<Task>): Task => ({ name, needs_values: [], ...more });
  const tasks = [
    task("export", { uses_files: "models", needs_values: ["prefix"] }),
    task("gather", { provides_files: "reports", uses_files: "" }),
    task("combine", { uses_files: "reports" }),
  ];
  const chains = [{ name: "both", tasks: ["gather", "combine"] }];

  it("names what the chosen tasks lack", () => {
    const form = { ...emptyForm(), tasks: ["export", "combine"] };
    expect(missing(form, tasks, chains)).toEqual({ files: ["models", "reports"], values: ["prefix"] });
  });

  it("does not ask for what a chain gathers for itself", () => {
    const form = { ...emptyForm(), chains: ["both"] };
    expect(missing(form, tasks, chains)).toEqual({ files: [], values: [] });
  });
});
