// A project file and the form which edits it, apart from how they are drawn. The form holds
// every setting the file has, so that saving cannot drop one.

export type FileSet =
  | { list: string[] }
  | { folder: { path: string; recursive?: boolean } }
  | { script: string };

export interface Project {
  revit_version: number;
  root: string;
  output?: string | null;
  files?: Record<string, FileSet>;
  values?: Record<string, string>;
  tasks?: string[];
  chains?: string[];
}

export type Kind = "folder" | "list" | "script";

export interface FileRow {
  name: string;
  kind: Kind;
  folder: string;
  recursive: boolean;
  /** One file per line. */
  list: string;
  script: string;
}

export interface ValueRow {
  name: string;
  value: string;
}

export interface Form {
  revit_version: string;
  root: string;
  output: string;
  files: FileRow[];
  values: ValueRow[];
  tasks: string[];
  chains: string[];
}

export const fileRow = (name = ""): FileRow =>
  ({ name, kind: "folder", folder: "", recursive: false, list: "", script: "" });

export const emptyForm = (): Form =>
  ({ revit_version: "2026", root: "", output: "", files: [], values: [], tasks: [], chains: [] });

function toRow(name: string, set: FileSet): FileRow {
  const row = fileRow(name);
  if ("list" in set) return { ...row, kind: "list", list: set.list.join("\n") };
  if ("script" in set) return { ...row, kind: "script", script: set.script };
  return { ...row, folder: set.folder.path, recursive: !!set.folder.recursive };
}

export const toForm = (p: Project): Form => ({
  revit_version: String(p.revit_version),
  root: p.root,
  output: p.output ?? "",
  files: Object.entries(p.files ?? {}).map(([name, set]) => toRow(name, set)),
  values: Object.entries(p.values ?? {}).map(([name, value]) => ({ name, value })),
  tasks: [...(p.tasks ?? [])],
  chains: [...(p.chains ?? [])],
});

function toSet(row: FileRow): FileSet {
  if (row.kind === "list") return { list: row.list.split("\n").map((l) => l.trim()).filter((l) => !!l) };
  if (row.kind === "script") return { script: row.script.trim() };
  return { folder: { path: row.folder.trim(), recursive: row.recursive } };
}

/** Why the form cannot be written as a file, or null. The server checks what it means. */
export function mistake(form: Form): string | null {
  if (!/^\d{4}$/.test(form.revit_version.trim())) return "Give the Revit version as a year.";
  if (!form.root.trim()) return "Give the root folder.";
  for (const [what, rows] of [["file set", form.files], ["value", form.values]] as const) {
    const names = rows.map((r) => r.name.trim());
    if (names.some((n) => !n)) return `Every ${what} needs a name.`;
    const twice = names.find((n, i) => names.indexOf(n) !== i);
    if (twice) return `There are two ${what}s called ${twice}.`;
  }
  return null;
}

export function toProject(form: Form): Project {
  const output = form.output.trim();
  return {
    revit_version: Number(form.revit_version),
    root: form.root.trim(),
    ...(output ? { output } : {}),
    files: Object.fromEntries(form.files.map((r) => [r.name.trim(), toSet(r)])),
    values: Object.fromEntries(form.values.map((r) => [r.name.trim(), r.value])),
    tasks: form.tasks,
    chains: form.chains,
  };
}

/** What the page knows of a task, as the flow builder's blocks say it. */
export interface Task {
  name: string;
  title?: string | null;
  error?: string | null;
  uses_files?: string | null;
  provides_files?: string | null;
  needs_values: string[];
}

export interface Chain {
  name: string;
  tasks: string[];
  error?: string | null;
}

/** File sets and values which the chosen tasks and chains need and the form lacks. */
export function missing(form: Form, tasks: Task[], chains: Chain[]) {
  const files = new Set<string>();
  const values = new Set<string>();
  const need = (name: string, gathered: Set<string>) => {
    const task = tasks.find((t) => t.name === name);
    if (!task) return;
    // a gathering task makes its file set rather than using one
    const uses = task.provides_files ? null : task.uses_files;
    if (uses && !gathered.has(uses) && !form.files.some((f) => f.name.trim() === uses)) files.add(uses);
    for (const value of task.needs_values) {
      if (!form.values.some((v) => v.name.trim() === value)) values.add(value);
    }
  };
  for (const name of form.tasks) need(name, new Set());
  for (const chain of chains.filter((c) => form.chains.includes(c.name))) {
    const gathered = new Set<string>();
    for (const name of chain.tasks) {
      need(name, gathered);
      const provides = tasks.find((t) => t.name === name)?.provides_files;
      if (provides) gathered.add(provides);
    }
  }
  return { files: [...files], values: [...values] };
}
