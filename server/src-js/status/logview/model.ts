// The sections of one log, and which of them are open. `version` changes on every section with
// something new in or under it, so that only those are drawn again.

import { type Kind, type Level, Parser, type Sink } from "./parser";

export interface Line {
  key: number;
  text: string;
  level: Level;
}

export interface Section {
  key: number;
  kind: Kind;
  title: string;
  items: (Line | Section)[];
  lines: number;
  errors: number;
  broken: string | null;
  open: boolean;
  /** Opened or closed by the reader, so it is left alone. */
  chosen: boolean;
  version: number;
}

export const isSection = (item: Line | Section): item is Section => "items" in item;

interface Placed {
  line: Line;
  path: Section[]; // outermost first
}

export class LogModel implements Sink {
  readonly sections: Section[] = [];
  private stack: Section[] = [];
  private last: Section | null = null;
  private keys = 0;
  private kept: Placed[] = [];
  private errors: Placed[] = [];
  private at = -1;
  private readonly parser: Parser;

  /** `limit` is the number of lines kept in the page. */
  constructor(private readonly limit = 20000, plain = false) {
    this.parser = new Parser(this, plain);
  }

  feed(text: string): void {
    this.parser.feed(text);
  }

  finish(): void {
    this.parser.finish();
  }

  open(kind: Kind, title: string): void {
    const section: Section = {
      key: ++this.keys, kind, title, items: [], lines: 0, errors: 0, broken: null,
      open: kind === "processing" || kind === "script" || kind === "output", chosen: false, version: 0,
    };
    const parent = this.stack[this.stack.length - 1];
    if (parent) parent.items.push(section);
    else this.sections.push(section);
    this.stack.push(section);
    this.touch(this.stack);
  }

  title(text: string): void {
    const section = [...this.stack].reverse().find((s) => s.kind === "dialog");
    if (!section) return;
    section.title = text;
    this.touch(this.stack);
  }

  line(text: string, level: Level): void {
    const placed: Placed = { line: { key: ++this.keys, text, level }, path: [...this.stack] };
    this.stack[this.stack.length - 1]?.items.push(placed.line);
    this.kept.push(placed);
    if (level === "error") this.errors.push(placed);
    for (const section of this.stack) {
      section.lines++;
      if (level !== "error") continue;
      section.errors++;
      // show what went wrong
      if (!section.chosen) section.open = true;
    }
    this.touch(this.stack);
    if (this.kept.length > this.limit) this.forget(this.kept.shift()!);
  }

  close(): void {
    this.last = this.stack.pop() ?? null;
  }

  broken(reason: string): void {
    if (!this.last) return;
    this.last.broken = reason;
    if (!this.last.chosen) this.last.open = true;
    this.touch([...this.stack, this.last]);
  }

  toggle(section: Section): void {
    section.chosen = true;
    section.open = !section.open;
    this.touch(this.pathTo(section));
  }

  all(open: boolean): void {
    const visit = (section: Section): void => {
      if (section.open !== open) section.chosen = true;
      section.open = open;
      section.version++;
      section.items.filter(isSection).forEach(visit);
    };
    this.sections.forEach(visit);
  }

  /** Opens the sections around the next error, and gives its line's key. */
  nextError(): number | null {
    if (!this.errors.length) return null;
    this.at = (this.at + 1) % this.errors.length;
    const { line, path } = this.errors[this.at]!;
    for (const section of path) section.open = true;
    this.touch(path);
    return line.key;
  }

  private forget({ line, path }: Placed): void {
    const parent = path[path.length - 1];
    const at = parent?.items.indexOf(line) ?? -1;
    if (at >= 0) parent!.items.splice(at, 1);
    if (this.errors[0]?.line === line) {
      this.errors.shift();
      this.at = Math.max(this.at - 1, -1);
    }
    this.touch(path);
  }

  private touch(path: Section[]): void {
    for (const section of path) section.version++;
  }

  private pathTo(wanted: Section, among: Section[] = this.sections): Section[] {
    for (const section of among) {
      if (section === wanted) return [section];
      const inside = this.pathTo(wanted, section.items.filter(isSection));
      if (inside.length) return [section, ...inside];
    }
    return [];
  }
}
