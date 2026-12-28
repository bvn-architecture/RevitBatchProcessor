import { describe, expect, it } from "vitest";

import { duration, ordered, outcome, tabTitle } from "./summary";
import type { FileReport, Run } from "./types";

const file = (state: string, started_ms = 0): FileReport => ({ path: state, state, attempts: 1, started_ms });
const run = (state: string, files: FileReport[], rest: Partial<Run> = {}): Run =>
  ({ id: "1", task: "t", state, files, list_log: false, before_log: false, after_log: false, ...rest });

describe("a run in the list", () => {
  it("counts what did not succeed", () => {
    expect(outcome(run("failed", [file("succeeded"), file("timed_out")])))
      .toEqual({ text: "1 of 2 files unsuccessful", bad: true });
    expect(outcome(run("succeeded", [file("succeeded")]))).toEqual({ text: "1 file", bad: false });
    expect(outcome(run("error", []))).toEqual({ text: "", bad: true });
    expect(outcome(run("nothing_to_do", [])).bad).toBe(false);
  });

  it("takes its time from the first file's start", () => {
    const files = [file("succeeded", 61_000), file("succeeded", 1_000)];
    expect(duration(run("succeeded", files, { finished_ms: 121_000 }))).toBe("0:02:00");
    expect(duration(run("error", [], { finished_ms: 5 }))).toBe("");
  });

  it("lists failures first and keeps each file's place", () => {
    const found = ordered([file("succeeded"), file("failed")]);
    expect(found.map((f) => [f.file.state, f.index])).toEqual([["failed", 1], ["succeeded", 0]]);
  });

  it("puts progress in the tab's title", () => {
    expect(tabTitle([])).toBe("Revit batch tasks");
    expect(tabTitle([run("running", [file("succeeded"), file("running")])])).toBe("▶ 1/2 · Revit batch tasks");
  });
});
