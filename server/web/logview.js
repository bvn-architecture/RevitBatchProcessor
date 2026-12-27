"use strict";
// A Revit Batch Processor log as collapsible sections. The rules are the same as duHast's
// batch_processor_log_utils.get_log_sections; change them together.
//
// Nothing here expects a log to be complete: a section left open by a crash, a time out or a
// run which is still going simply stays open.

const LogView = (() => {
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
  const baseName = path => path.trim().split(/[\\/]/).pop();

  // `sink` receives open(kind, title), title(text), line(text, level), close() and
  // broken(reason) for the current section.
  class Parser {
    constructor(sink) {
      this.sink = sink;
      this.open = [];  // the kinds of the open sections, outermost first
      this.rest = "";
      this.processed = false;
      this.traceback = false;
    }

    feed(text) {
      const lines = (this.rest + text).split("\n");
      this.rest = lines.pop();
      for (const line of lines) this.line(line.replace(/\r+$/, ""));
    }

    // The log has ended, possibly in the middle of a line or of a section.
    finish() {
      if (this.rest) this.line(this.rest.replace(/\r+$/, ""));
      this.rest = "";
      if (this.open[0] === "processing") {
        this.closeTo(0);
        this.sink.broken("the log ends before this finished");
      }
    }

    start(kind, title) {
      this.sink.open(kind, title);
      this.open.push(kind);
    }

    closeTo(depth) {
      while (this.open.length > depth) {
        this.open.pop();
        this.sink.close();
      }
    }

    // closes the innermost section of this kind, and what is inside it
    end(kind) {
      const at = this.open.lastIndexOf(kind);
      if (at >= 0) this.closeTo(at);
    }

    level(message, body) {
      if (this.traceback) {
        // the indented frames, then the line naming the error
        if (!/^\s/.test(body)) this.traceback = false;
        return "error";
      }
      if (/Traceback \(most recent call last\)/.test(message)) this.traceback = true;
      if (ERRORS.some(e => e.test(message))) return "error";
      return WARNINGS.some(w => w.test(message)) ? "warning" : "";
    }

    line(raw) {
      const message = raw.replace(TIME, "");
      const task = /^\t- ?/.test(message);  // written while Revit has the file
      const body = message.replace(/^\t- ?/, "");
      const processing = task && PROCESSING.exec(body);
      let level = this.level(message, body);
      let after = null;

      if (this.open[this.open.length - 1] === "dialog" && task) this.end("dialog");

      if (processing || (task && !this.processed && body === "Task script operation started.")) {
        this.closeTo(0);
        this.start("processing", processing ? "Processing " + baseName(processing[1]) : "Processing");
        this.processed = true;
      } else if (this.open[0] === "processing" &&
                 (/Revit process \(PID: \d+\) has exited!/.test(message) || /WARNING: Timed-out/.test(message))) {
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
        after = () => this.closeTo(0);
      }

      this.sink.line(raw, level);
      if (body === "...sent.") this.end("dialog");
      if (after) after();
    }
  }

  // Sections as plain objects.
  function tree() {
    const root = { items: [] };
    const stack = [root];
    let last = null;
    const top = () => stack[stack.length - 1];
    const sink = {
      open(kind, title) {
        const section = { kind, title, items: [], broken: null };
        top().items.push(section);
        stack.push(section);
      },
      title(text) {
        const at = stack.map(s => s.kind).lastIndexOf("dialog");
        if (at > 0) stack[at].title = text;
      },
      line(text, level) { top().items.push({ text, level }); },
      close() { last = stack.pop(); },
      broken(reason) { if (last) last.broken = reason; },
    };
    return { root, sink };
  }

  // Draws into `box`, adding to what is there as more of the log arrives.
  class Display {
    constructor(box, limit = 20000) {
      this.box = box;
      this.limit = limit;  // lines kept in the page
      box.replaceChildren();
      this.stack = [];
      this.last = null;
      this.lines = 0;
      this.errors = [];
      this.parser = new Parser(this);
    }

    open(kind, title) {
      const node = document.createElement("div");
      node.className = "log-section " + kind;
      const head = document.createElement("button");
      head.type = "button";
      head.className = "log-head";
      const body = document.createElement("div");
      body.className = "log-body";
      const section = {
        node, head, body, title, lines: 0, errors: 0, broken: null, chosen: false,
        open: kind === "processing" || kind === "script",
      };
      head.onclick = () => { section.chosen = true; section.open = !section.open; this.header(section); };
      node.append(head, body);
      (this.stack.length ? this.stack[this.stack.length - 1].body : this.box).append(node);
      this.stack.push(section);
      this.header(section);
    }

    header(section) {
      section.body.hidden = !section.open;
      section.head.setAttribute("aria-expanded", section.open);
      let text = `${section.open ? "⊟" : "⊞"} ${section.title} · ${section.lines} lines`;
      if (section.errors) text += ` · ${section.errors} error${section.errors > 1 ? "s" : ""}`;
      if (section.broken) text += ` · ${section.broken}`;
      section.head.textContent = text;
      section.head.classList.toggle("bad", section.errors > 0 || !!section.broken);
    }

    title(text) {
      const section = [...this.stack].reverse().find(s => s.node.classList.contains("dialog"));
      if (section) { section.title = text; this.header(section); }
    }

    line(text, level) {
      if (++this.lines > this.limit) {
        const oldest = this.box.querySelector(".log-line");
        if (oldest) oldest.remove();
      }
      const node = document.createElement("div");
      node.className = "log-line " + level;
      node.textContent = text || " ";
      (this.stack.length ? this.stack[this.stack.length - 1].body : this.box).append(node);
      if (level === "error") this.errors.push({ node, sections: [...this.stack] });
      for (const section of this.stack) {
        section.lines++;
        if (level === "error") {
          section.errors++;
          // show what went wrong, unless the reader has closed it
          if (!section.chosen) section.open = true;
        }
        this.header(section);
      }
    }

    close() { this.last = this.stack.pop(); }

    broken(reason) {
      if (!this.last) return;
      this.last.broken = reason;
      if (!this.last.chosen) this.last.open = true;
      this.header(this.last);
    }

    all(open) {
      for (const head of this.box.querySelectorAll(".log-head"))
        if ((head.getAttribute("aria-expanded") === "true") !== open) head.click();
    }

    // Scrolls to the next error, opening the sections around it.
    nextError() {
      if (!this.errors.length) return;
      this.at = this.at === undefined ? 0 : (this.at + 1) % this.errors.length;
      const { node, sections } = this.errors[this.at];
      for (const section of sections) { section.open = true; this.header(section); }
      node.scrollIntoView({ block: "center" });
    }
  }

  return { Parser, tree, Display };
})();

if (typeof module !== "undefined") module.exports = LogView;
