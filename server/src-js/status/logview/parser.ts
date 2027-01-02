// A Revit Batch Processor log as nested sections. The rules are the same as duHast's
// batch_processor_log_utils.get_log_sections; change them together.
//
// Nothing here expects a log to be complete: a section left open by a crash, a time out or a
// run which is still going simply stays open.

export type Level = "" | "warning" | "error";
export type Kind = "startup" | "processing" | "script" | "dialog" | "shutdown" | "output";

/** Where the parser puts what it reads. All calls are about the current section. */
export interface Sink {
  open(kind: Kind, title: string): void;
  title(text: string): void;
  line(text: string, level: Level): void;
  close(): void;
  /** The section closed last did not finish. */
  broken(reason: string): void;
}

// "15:43:20 : " from the console, "18/05/2021 15:57:53 : " from a plain text log
const TIME = /^(?:\d\d\/\d\d\/\d{4} )?\d\d:\d\d:\d\d : /;
const ERRORS = [
  /(^|- )ERROR:/,
  /Script Exception:/,
  /Exception: \[/,
  /\.NET exception:/,
  /Traceback \(most recent call last\)/,
  /An unrecoverable error has occurred/,
  /WARNING: Timed-out/,
  /\[ REVIT ERROR MESSAGE \]/,
  /:: \[False\]\s*$/,
];
const WARNINGS = [/WARNING:/, /busy or unresponsive/, /Revit dialog box detected!/];
const PROCESSING = /^Processing file \(\d+ of \d+\): (.*)$/;
const baseName = (path: string): string => path.trim().split(/[\\/]/).pop() ?? "";

export class Parser {
  private open: Kind[] = []; // the open sections, outermost first
  private rest = "";
  private processed = false;
  private traceback = false;

  /** `plain` is for output which is not a Revit log: errors are marked, nothing is grouped. */
  constructor(private readonly sink: Sink, private readonly plain = false) {}

  /** Takes the log in pieces of any size. */
  feed(text: string): void {
    const lines = (this.rest + text).split("\n");
    this.rest = lines.pop() ?? "";
    for (const line of lines) this.line(line.replace(/\r+$/, ""));
  }

  /** The log has ended, possibly in the middle of a line or of a section. */
  finish(): void {
    if (this.rest) this.line(this.rest.replace(/\r+$/, ""));
    this.rest = "";
    if (this.open[0] === "processing") {
      this.closeTo(0);
      this.sink.broken("the log ends before this finished");
    }
  }

  private start(kind: Kind, title: string): void {
    this.sink.open(kind, title);
    this.open.push(kind);
  }

  private closeTo(depth: number): void {
    while (this.open.length > depth) {
      this.open.pop();
      this.sink.close();
    }
  }

  /** Closes the innermost section of this kind, and what is inside it. */
  private end(kind: Kind): void {
    const at = this.open.lastIndexOf(kind);
    if (at >= 0) this.closeTo(at);
  }

  private level(message: string, body: string): Level {
    if (this.traceback) {
      // the indented frames, then the line naming the error
      if (!/^\s/.test(body)) this.traceback = false;
      return "error";
    }
    if (/Traceback \(most recent call last\)/.test(message)) this.traceback = true;
    if (ERRORS.some((e) => e.test(message))) return "error";
    return WARNINGS.some((w) => w.test(message)) ? "warning" : "";
  }

  private line(raw: string): void {
    const message = raw.replace(TIME, "");
    const task = /^\t- ?/.test(message); // written while Revit has the file
    const body = message.replace(/^\t- ?/, "");
    const processing = task ? PROCESSING.exec(body) : null;
    let level = this.level(message, body);
    let last = false; // the file's section closes after this line

    if (this.plain) {
      if (!this.open.length) this.start("output", "Output");
      this.sink.line(raw, level);
      return;
    }

    if (this.open[this.open.length - 1] === "dialog" && task) this.end("dialog");

    if (processing || (task && !this.processed && body === "Task script operation started.")) {
      this.closeTo(0);
      this.start("processing", processing ? "Processing " + baseName(processing[1] ?? "") : "Processing");
      this.processed = true;
    } else if (
      this.open[0] === "processing" &&
      (/Revit process \(PID: \d+\) has exited!/.test(message) || /WARNING: Timed-out/.test(message))
    ) {
      this.closeTo(0);
      this.sink.broken("Revit stopped before the script finished");
      this.start("shutdown", "Shut down");
      level = "error";
    } else if (!this.open.length) {
      this.start(this.processed ? "shutdown" : "startup", this.processed ? "Shut down" : "Start up");
    }

    if (body === "Revit dialog box detected!") {
      this.end("dialog");
      this.start("dialog", "Dialog box");
    } else if (/^Dialog box title: /.test(body.trim()) && this.open.includes("dialog")) {
      this.sink.title("Dialog box: " + body.trim().slice(18).replace(/^'|'$/g, ""));
    } else if (task && body.startsWith("Running script: ")) {
      this.end("script");
      if (this.open[0] === "processing") this.start("script", "Script " + baseName(body.slice(16)));
    } else if (task && /^(Task script operation completed|Closed |Closing )/.test(body)) {
      this.end("script");
    } else if (task && body === "Operation completed." && this.open[0] === "processing") {
      this.end("script");
      last = true;
    }

    this.sink.line(raw, level);
    if (body === "...sent.") this.end("dialog");
    if (last) this.closeTo(0);
  }
}
