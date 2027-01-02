import { describe, expect, it } from "vitest";

import { isSection, LogModel, type Section } from "./model";

const WHOLE = [
  "10:00:00 : Batch Revit File Processing",
  "10:00:01 : \t- Processing file (1 of 1): C:\\models\\a.rvt",
  "10:00:01 : \t- Task script operation started.",
  "10:00:02 : \t- Running script: C:\\scripts\\check.py",
  "10:00:03 : \t- hello",
  "10:00:04 : \t- Task script operation completed.",
  "10:00:05 : \t- Operation completed.",
  "10:00:06 : Finished",
].join("\r\n") + "\r\n";

const read = (text: string, finish = true): LogModel => {
  const model = new LogModel();
  model.feed(text);
  if (finish) model.finish();
  return model;
};
const all = (sections: Section[]): Section[] => sections.flatMap((s) => [s, ...all(s.items.filter(isSection))]);
const named = (model: LogModel, kind: string) => all(model.sections).find((s) => s.kind === kind)!;

describe("a log", () => {
  it("is divided into start up, each file and shut down", () => {
    const model = read(WHOLE);
    expect(model.sections.map((s) => s.title)).toEqual(["Start up", "Processing a.rvt", "Shut down"]);
    expect(named(model, "script").title).toBe("Script check.py");
    expect(model.sections.map((s) => s.broken)).toEqual([null, null, null]);
  });

  it("reads the same in pieces of any size", () => {
    const model = new LogModel();
    for (const piece of WHOLE.match(/[\s\S]{1,7}/g)!) model.feed(piece);
    model.finish();
    const shape = (m: LogModel) => all(m.sections).map((s) => [s.title, s.lines]);
    expect(shape(model)).toEqual(shape(read(WHOLE)));
  });

  it("says so when it is cut off, but not while it is still being written", () => {
    const cut = WHOLE.slice(0, WHOLE.indexOf("hello") + 3);
    expect(named(read(cut), "processing").broken).toBe("the log ends before this finished");
    expect(named(read(cut, false), "processing").broken).toBeNull();
  });

  it("marks a traceback, and opens what holds an error", () => {
    const model = read(WHOLE.replace("\t- hello", "\t- Traceback (most recent call last):\n\t-   File x\n\t- ValueError"));
    expect(named(model, "script")).toMatchObject({ errors: 3, open: true });
  });

  it("leaves closed what the reader closed", () => {
    const model = new LogModel();
    model.feed(WHOLE.slice(0, WHOLE.indexOf("10:00:03")));
    model.toggle(named(model, "script"));
    model.feed("10:00:03 : \t- ERROR: no\n");
    expect(named(model, "script").open).toBe(false);
    expect(model.nextError()).not.toBeNull();
    expect(named(model, "script").open).toBe(true);
  });

  it("forgets the oldest lines past its limit", () => {
    const model = new LogModel(3);
    model.feed("ERROR: one\ntwo\nthree\nfour\n");
    expect(model.sections[0]!.items).toHaveLength(3);
    expect(model.sections[0]!.lines).toBe(4);
    expect(model.nextError()).toBeNull();
  });

  it("opens and closes all", () => {
    const model = read(WHOLE);
    model.all(false);
    expect(all(model.sections).some((s) => s.open)).toBe(false);
    model.all(true);
    expect(all(model.sections).every((s) => s.open)).toBe(true);
  });
});

describe("output which is not a Revit log", () => {
  it("is one open list of lines, with the errors marked", () => {
    const model = new LogModel(100, true);
    model.feed("Combining report files. ..[True]\nRunning script: x.py\nWriting :: [False]\n");
    model.finish();
    expect(model.sections).toHaveLength(1);
    const output = model.sections[0]!;
    expect([output.kind, output.open, output.lines, output.errors, output.broken])
      .toEqual(["output", true, 3, 1, null]);
  });
});
