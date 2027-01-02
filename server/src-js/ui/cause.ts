// The server's messages carry whole paths into its run folders and a traceback. In a row
// there is room for what went wrong.

/** Each path cut to its file's name. */
export const shortPaths = (text: string): string =>
  text.replace(/[A-Za-z]:\\[^\s:'"]*[\\/]/g, "").replace(/(^|\s)\/(?:[^\s:'"/]+\/)+/g, "$1");

/** The line of a message which says what happened, short enough for a row. */
export function cause(message: string): string {
  const lines = message.split("\n").map((l) => l.trim()).filter((l) => !!l);
  // Python's traceback gives the exception again as .NET sees it, which adds nothing
  const telling = lines.filter((l) => /exception|error|fail/i.test(l) && !l.startsWith(".NET exception"));
  const line = shortPaths(telling.pop() ?? lines[0] ?? "").replace(/^Exception: (\[\w+\] )?/, "");
  return line.length > 90 ? line.slice(0, 89).trimEnd() + "…" : line;
}
