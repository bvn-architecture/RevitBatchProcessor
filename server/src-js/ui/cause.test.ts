import { describe, expect, it } from "vitest";

import { cause } from "./cause";

describe("what a row says went wrong", () => {
  it("cuts the paths of the run folder to file names", () => {
    expect(cause("file list script C:\\Users\\a\\runs\\01\\scripts\\models/Post.py: failed with exit code: 1; see list.log"))
      .toBe("file list script Post.py: failed with exit code: 1; see list.log");
  });

  it("takes the exception of a traceback", () => {
    expect(cause("C:\\a\\export.py\n\r\nException: [Exception] Export failed: nwc\r\n.NET exception: [PythonException] x\r\n"))
      .toBe("Export failed: nwc");
  });

  it("marks what it left off", () => {
    expect(cause("error ".repeat(40))).toHaveLength(90);
    expect(cause("")).toBe("");
  });
});
