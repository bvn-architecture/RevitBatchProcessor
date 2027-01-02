// The sections of the form, in the order of the project file.

import { Choices } from "../ui/Choices";
import { Section } from "../ui/Section";
import { type Chain, type FileRow, fileRow, type Form, type Kind, type Task, type ValueRow } from "./model";

export interface SectionProps {
  form: Form;
  change: (part: Partial<Form>) => void;
}

const replaced = <T,>(rows: T[], index: number, row: T): T[] => rows.map((r, i) => (i === index ? row : r));
const without = <T,>(rows: T[], index: number): T[] => rows.filter((_, i) => i !== index);

export function ProjectSection({ form, change }: SectionProps) {
  const folder = (key: "root" | "output", label: string, placeholder: string) => (
    <div className="row">
      <label className="wide">
        {label}
        <input value={form[key]} placeholder={placeholder} onChange={(e) => change({ [key]: e.target.value })} />
      </label>
    </div>
  );
  return (
    <Section title="Project" open hint="Folders are on the machine the server runs on.">
      <div className="row">
        <label>
          Revit version{" "}
          <input type="number" min={2026} value={form.revit_version}
                 onChange={(e) => change({ revit_version: e.target.value })} />
        </label>
      </div>
      {folder("root", "Root folder", "D:\\Projects\\House")}
      {folder("output", "Output folder", "_Output in the root")}
    </Section>
  );
}

const KINDS: Record<Kind, string> = { folder: "a folder", list: "listed files", script: "a script chooses" };

function FileSetRow({ row, scripts, set, remove }:
  { row: FileRow; scripts: string[]; set: (row: FileRow) => void; remove: () => void }) {
  const edit = (part: Partial<FileRow>) => set({ ...row, ...part });
  return (
    <div className="entry line">
      <div className="row">
        <label>Name <input size={16} value={row.name} onChange={(e) => edit({ name: e.target.value })} /></label>
        <label>
          Files from{" "}
          <select value={row.kind} onChange={(e) => edit({ kind: e.target.value as Kind })}>
            {Object.entries(KINDS).map(([kind, text]) => <option key={kind} value={kind}>{text}</option>)}
          </select>
        </label>
        <button type="button" title="Remove" onClick={remove}>✕</button>
      </div>
      {row.kind === "folder" && (
        <div className="row">
          <label className="wide">
            Folder
            <input value={row.folder} placeholder="relative to the root"
                   onChange={(e) => edit({ folder: e.target.value })} />
          </label>
          <label>
            <input type="checkbox" checked={row.recursive} onChange={(e) => edit({ recursive: e.target.checked })} />
            {" "}and folders inside it
          </label>
        </div>
      )}
      {row.kind === "list" && (
        <label className="wide">
          One file per line, relative to the root
          <textarea rows={4} value={row.list} onChange={(e) => edit({ list: e.target.value })} />
        </label>
      )}
      {row.kind === "script" && (
        <div className="row">
          <label className="wide">
            Script of the library
            <select value={row.script} onChange={(e) => edit({ script: e.target.value })}>
              <option value="">choose…</option>
              {/* kept, though the library no longer has it, until something else is chosen */}
              {row.script && !scripts.includes(row.script) && <option>{row.script}</option>}
              {scripts.map((s) => <option key={s}>{s}</option>)}
            </select>
          </label>
        </div>
      )}
    </div>
  );
}

export function FilesSection({ form, change, scripts, wanted }:
  SectionProps & { scripts: string[]; wanted: string[] }) {
  const add = (name: string) => change({ files: [...form.files, fileRow(name)] });
  return (
    <Section title="File sets" warn={wanted.length ? "A chosen block needs a file set" : undefined}
           hint="Named sets of files. A block says which name it works on.">
      {wanted.map((name) => (
        <div key={name} className="row bad">
          A chosen block needs the file set “{name}”.
          <button type="button" onClick={() => add(name)}>Add it</button>
        </div>
      ))}
      {form.files.map((row, i) => (
        <FileSetRow key={i} row={row} scripts={scripts} set={(r) => change({ files: replaced(form.files, i, r) })}
                    remove={() => change({ files: without(form.files, i) })} />
      ))}
      <button type="button" onClick={() => add("")}>+ file set</button>
    </Section>
  );
}

export function ValuesSection({ form, change, wanted }: SectionProps & { wanted: string[] }) {
  const add = (name: string) => change({ values: [...form.values, { name, value: "" }] });
  const set = (i: number, row: ValueRow) => change({ values: replaced(form.values, i, row) });
  return (
    <Section title="Values" warn={wanted.length ? "A chosen block needs a value" : undefined}
           hint="Handed to the scripts, e.g. a view name prefix.">
      {wanted.map((name) => (
        <div key={name} className="row bad">
          A chosen block needs the value “{name}”.
          <button type="button" onClick={() => add(name)}>Add it</button>
        </div>
      ))}
      {form.values.map((row, i) => (
        <div key={i} className="row">
          <label>Name <input size={20} value={row.name} onChange={(e) => set(i, { ...row, name: e.target.value })} /></label>
          <label className="wide">
            Value
            <input value={row.value} onChange={(e) => set(i, { ...row, value: e.target.value })} />
          </label>
          <button type="button" title="Remove" onClick={() => change({ values: without(form.values, i) })}>✕</button>
        </div>
      ))}
      <button type="button" onClick={() => add("")}>+ value</button>
    </Section>
  );
}

const needs = (t: Task): string => t.error ? "has a mistake" : [
  t.provides_files ? `gathers ${t.provides_files}` : t.uses_files && `files: ${t.uses_files}`,
  t.needs_values.length && `values: ${t.needs_values.join(", ")}`,
].filter((part) => !!part).join(" · ");

export function TasksSection({ form, change, tasks, warn }:
  SectionProps & { tasks: Task[]; warn: string | undefined }) {
  return (
    <Section title={`Blocks · ${form.tasks.length} chosen`} warn={warn}
           hint="Which blocks the status page offers to run on this project. Flows can use any.">
      <Choices unknownText="not in the script library" chosen={form.tasks} set={(names) => change({ tasks: names })}
               choices={tasks.map((t) => ({ name: t.name, label: t.title || t.name, detail: needs(t) }))} />
    </Section>
  );
}

export function ChainsSection({ form, change, chains, warn }:
  SectionProps & { chains: Chain[]; warn: string | undefined }) {
  return (
    <Section title={`Library flows · ${form.chains.length} chosen`} warn={warn}
           hint="Flows of the script library which the status page offers for this project.">
      <Choices unknownText="not in the script library" chosen={form.chains} set={(names) => change({ chains: names })}
               choices={chains.map((c) => ({ name: c.name, label: c.name, detail: c.error ?? c.tasks.join(" → ") }))} />
    </Section>
  );
}
