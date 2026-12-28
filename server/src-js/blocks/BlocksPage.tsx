import { useCallback, useEffect, useState } from "react";

import { get, message, projectUrl, read, send } from "../ui/api";
import { Choices } from "../ui/Choices";
import { confirmed, mayLoseChanges } from "../ui/dialog";
import { Header } from "../ui/Header";
import { openAll, Section } from "../ui/Section";
import { type Form, mistake, type Source, sourceOf, type TaskFile, toForm, toTask, WORKSETS } from "./model";

interface Listed {
  name: string;
  title?: string | null;
  made: boolean;
  uses_files?: string | null;
  provides_files?: string | null;
}

interface Answer {
  task: TaskFile;
  source: Source | null;
  revision: string;
  used_by: string[];
}

interface Editing {
  /** null for a new block, whose name is not settled yet. */
  name: string | null;
  revision: string | null;
  task: TaskFile;
  form: Form;
  usedBy: string[];
  /** The form as it was loaded or saved, to tell whether it has been changed. */
  kept: string;
}

const NEW: TaskFile = { scripts: [] };

const loaded = (name: string, answer: Answer): Editing => {
  const form = toForm(answer.task, answer.source);
  return {
    name, revision: answer.revision, task: answer.task, form,
    usedBy: answer.used_by, kept: JSON.stringify(form),
  };
};

const blockUrl = (name: string) => `/api/blocks/${encodeURIComponent(name)}`;
const showInAddress = (name: string | null) =>
  history.replaceState(null, "", name ? `/blocks?name=${encodeURIComponent(name)}` : "/blocks");

/** The scripts sent for a project; reading them takes the token. */
function useSentScripts(project: string): string[] {
  const [scripts, setScripts] = useState<string[]>([]);
  useEffect(() => {
    let stale = false;
    setScripts([]);
    if (project) {
      void get(`${projectUrl(project)}/scripts`)
        .then((r) => (r.ok ? (r.json() as Promise<string[]>) : []))
        .then((found) => {
          if (!stale) setScripts(found);
        });
    }
    return () => {
      stale = true;
    };
  }, [project]);
  return scripts;
}

export function BlocksPage() {
  const [blocks, setBlocks] = useState<Listed[]>([]);
  const [projects, setProjects] = useState<string[]>([]);
  const [editing, setEditing] = useState<Editing | null>(null);
  const [newName, setNewName] = useState("");
  // goes up when another block is opened, so that which sections are open does not carry over
  const [shown, setShown] = useState(0);
  const [problem, setProblem] = useState("");
  const [result, setResult] = useState({ text: "", good: true });
  const scripts = useSentScripts(editing?.form.project ?? "");

  const changed = !!editing && JSON.stringify(editing.form) !== editing.kept;

  const loadLists = useCallback(async () => {
    try {
      const [blocks, projects] = await Promise.all([
        read<Listed[]>("/api/blocks"), read<{ name: string; error?: string | null }[]>("/api/projects")]);
      setBlocks(blocks);
      setProjects(projects.filter((p) => !p.error).map((p) => p.name));
      setProblem("");
    } catch (error) {
      setProblem(message(error));
    }
  }, []);

  const show = useCallback((next: Editing) => {
    setEditing(next);
    setShown((n) => n + 1);
    setNewName("");
    setResult({ text: "", good: true });
    showInAddress(next.name);
  }, []);

  const open = useCallback(async (name: string) => {
    try {
      show(loaded(name, await read<Answer>(`${blockUrl(name)}/definition`)));
      setProblem("");
    } catch (error) {
      setProblem(message(error));
    }
  }, [show]);

  const startNew = useCallback((project = "", script = "") => {
    const form = { ...toForm(NEW, null), project, script };
    show({ name: null, revision: null, task: NEW, form, usedBy: [], kept: JSON.stringify(form) });
  }, [show]);

  useEffect(() => {
    void loadLists();
    const asked = new URLSearchParams(location.search);
    const name = asked.get("name");
    const script = asked.get("script");
    if (name) void open(name);
    else if (script) startNew(asked.get("project") ?? "", script);
  }, [loadLists, open, startNew]);

  useEffect(() => {
    if (!changed) return;
    const warn = (event: BeforeUnloadEvent) => event.preventDefault();
    addEventListener("beforeunload", warn);
    return () => removeEventListener("beforeunload", warn);
  }, [changed]);

  const mayLeave = async () => !changed || await mayLoseChanges();

  const change = (part: Partial<Form>) => {
    setEditing((now) => now && { ...now, form: { ...now.form, ...part } });
    setResult({ text: "", good: true });
  };

  const save = async () => {
    if (!editing) return;
    const name = editing.name ?? newName.trim();
    const isNew = !editing.name;
    const wrong = !name ? "Give the block a name." : mistake(editing.form, isNew);
    if (wrong) {
      openAll(true); // what is wrong may be in a closed section
      return setResult({ text: wrong, good: false });
    }
    const body = {
      task: toTask(editing.form, editing.task),
      ...(isNew || editing.form.copy ? { source: sourceOf(editing.form) } : {}),
      ...(editing.revision ? { revision: editing.revision } : {}),
    };
    const sent = await send("PUT", blockUrl(name), body);
    if (!sent) return;
    if (!sent.ok) return setResult({ text: sent.error, good: false });
    setEditing(loaded(name, (await sent.response.json()) as Answer));
    setResult({ text: "Saved.", good: true });
    showInAddress(name);
    void loadLists();
  };

  const remove = async () => {
    if (!editing?.name) return;
    const question = { title: `Delete the block "${editing.name}"?`, body: "Its copy of the scripts goes with it." };
    if (!await confirmed({ ...question, confirm: "Delete", danger: true })) return;
    const sent = await send("DELETE", blockUrl(editing.name));
    if (!sent) return;
    if (!sent.ok) return setResult({ text: sent.error, good: false });
    setEditing(null);
    showInAddress(null);
    void loadLists();
  };

  const made = blocks.filter((b) => b.made);
  const fileSets = [...new Set(blocks.flatMap((b) => [b.uses_files, b.provides_files]).filter((s) => !!s))];
  const form = editing?.form;
  const copying = !!editing && (!editing.name || !!form?.copy);
  const scriptChoice = (key: "script" | "before" | "after", label: string, none: string) => (
    <label className="wide">
      {label}
      <select value={form![key]} onChange={(e) => change({ [key]: e.target.value })}>
        <option value="">{none}</option>
        {form![key] && !scripts.includes(form![key]) && <option>{form![key]}</option>}
        {scripts.map((s) => <option key={s}>{s}</option>)}
      </select>
    </label>
  );
  const number = (key: "instances" | "perFile" | "stagger", label: string, least: number, placeholder = "") => (
    <label>
      {label}{" "}
      <input type="number" min={least} placeholder={placeholder} value={form![key]}
             onChange={(e) => change({ [key]: e.target.value })} />
    </label>
  );
  const setting = (i: number, part: Partial<Form["settings"][number]>) =>
    change({ settings: form!.settings.map((s, at) => (at === i ? { ...s, ...part } : s)) });

  return (
    <div className="page editor-page">
      <Header title="Blocks" />
      <p className="bad" role="alert">{problem}</p>
      <main className="columns">
        <nav>
          <h2>Blocks made here</h2>
          <ul>
            {made.map((b) => (
              <li key={b.name}>
                <button type="button" aria-current={editing?.name === b.name}
                        onClick={async () => { if (await mayLeave()) void open(b.name); }}>{b.title || b.name}</button>
              </li>
            ))}
            {!made.length && <li className="soft">None yet.</li>}
          </ul>
          <button type="button" onClick={async () => { if (await mayLeave()) startNew(); }}>+ new block</button>
        </nav>
        {!editing || !form ? (
          <p className="soft">
            Choose a block, or make a new one from a script which was sent to a project. To send and try
            one, start a <a href="/">live session</a> on the status page.
          </p>
        ) : (
          <form autoComplete="off" onSubmit={(e) => { e.preventDefault(); void save(); }}>
            {editing.name
              ? <h2 className="name">{editing.name}</h2>
              : <label className="name">Name <input maxLength={60} value={newName}
                                                    onChange={(e) => setNewName(e.target.value)} /></label>}
            {!!editing.usedBy.length && <p className="soft">Used by {editing.usedBy.join(", ")}.</p>}
            <div className="bar">
              <button type="button" className="link" onClick={() => openAll(true)}>Expand all</button>
              <button type="button" className="link" onClick={() => openAll(false)}>Collapse all</button>
            </div>
            <div key={shown}>
              <Section title="Block" open hint="What the flow builder shows, and the files it works on.">
                <div className="row">
                  <label className="wide">Title
                    <input value={form.title} onChange={(e) => change({ title: e.target.value })} />
                  </label>
                </div>
                <div className="row">
                  <label className="wide">Description
                    <input value={form.description} onChange={(e) => change({ description: e.target.value })} />
                  </label>
                </div>
                <div className="row">
                  <label>It{" "}
                    <select value={form.gathers ? "gathers" : "works"}
                            onChange={(e) => change({ gathers: e.target.value === "gathers" })}>
                      <option value="works">works in Revit on the file set</option>
                      <option value="gathers">gathers, outside Revit, the file set</option>
                    </select>
                  </label>
                  <label htmlFor="file-set">File set</label>
                  <input id="file-set" list="file-sets" value={form.fileSet} placeholder="e.g. models"
                         onChange={(e) => change({ fileSet: e.target.value })} />
                  <datalist id="file-sets">{fileSets.map((s) => <option key={s} value={s!} />)}</datalist>
                </div>
                <label className="choice">
                  <input type="checkbox" checked={form.changesModels}
                         onChange={(e) => change({ changesModels: e.target.checked })} />
                  {" "}Changes models: it saves, synchronises or moves files
                  <span className="soft"> — said before it is run</span>
                </label>
              </Section>
              <Section title="Scripts" open={!editing.name}
                       hint="The block keeps its own copy of the project's sent scripts, so later trials do not change it.">
                {editing.name && (
                  <label className="choice">
                    <input type="checkbox" checked={form.copy} onChange={(e) => change({ copy: e.target.checked })} />
                    {" "}Copy the scripts again when saving
                    <span className="soft"> — now from {form.project || "?"}: {form.script || "?"}</span>
                  </label>
                )}
                {copying && (
                  <>
                    <div className="row">
                      <label>Sent to project{" "}
                        <select value={form.project}
                                onChange={(e) => change({ project: e.target.value, script: "", before: "", after: "" })}>
                          <option value="">choose…</option>
                          {projects.map((p) => <option key={p}>{p}</option>)}
                        </select>
                      </label>
                    </div>
                    <div className="row">{scriptChoice("script", "Script which does the work", "choose…")}</div>
                    {!form.gathers && (
                      <>
                        <div className="row">{scriptChoice("before", "Run outside Revit first", "nothing")}</div>
                        <div className="row">{scriptChoice("after", "Run outside Revit afterwards", "nothing")}</div>
                        {form.after && (
                          <label className="row">
                            <input type="checkbox" checked={form.afterAlways}
                                   onChange={(e) => change({ afterAlways: e.target.checked })} />
                            Run it even if files failed, or none were processed
                          </label>
                        )}
                      </>
                    )}
                  </>
                )}
              </Section>
              <Section title="Values" hint="Read by the script with rbp.value.">
                <div className="row">
                  <label className="wide">Values the project must have, separated by commas
                    <input value={form.needsValues} onChange={(e) => change({ needsValues: e.target.value })} />
                  </label>
                </div>
                <p className="soft">Settings which each step of a flow can set:</p>
                {form.settings.map((s, i) => (
                  <div key={i} className="row">
                    <input aria-label="Name" placeholder="name" size={14} value={s.name}
                           onChange={(e) => setting(i, { name: e.target.value })} />
                    <input aria-label="Label" placeholder="label" size={20} value={s.label}
                           onChange={(e) => setting(i, { label: e.target.value })} />
                    <input aria-label="Default" placeholder="if not set" size={16} value={s.default}
                           onChange={(e) => setting(i, { default: e.target.value })} />
                    <button type="button" title="Remove"
                            onClick={() => change({ settings: form.settings.filter((_, at) => at !== i) })}>✕</button>
                  </div>
                ))}
                <button type="button"
                        onClick={() => change({ settings: [...form.settings, { name: "", label: "", default: "" }] })}>
                  + setting
                </button>
              </Section>
              <Section title="Reads the output of" hint="Blocks whose output the script reads with rbp.output_of.">
                <Choices chosen={form.needsOutputOf} set={(names) => change({ needsOutputOf: names })}
                         unknownText="there is no such block"
                         choices={blocks.filter((b) => b.name !== editing.name)
                           .map((b) => ({ name: b.name, label: b.title || b.name, detail: "" }))} />
              </Section>
              <Section title="Running it" hint="A step of a flow can change these.">
                <div className="row">
                  <label>Worksets{" "}
                    <select value={form.worksets} onChange={(e) => change({ worksets: e.target.value })}>
                      {WORKSETS.map((w) => <option key={w} value={w}>{w.replace("_", " ")}</option>)}
                    </select>
                  </label>
                </div>
                <div className="row">{number("instances", "Revit instances", 1)}</div>
                <div className="row">{number("stagger", "Seconds between them", 0, "server's")}</div>
                <div className="row">{number("perFile", "Seconds allowed per file", 1)}</div>
              </Section>
            </div>
            <div className="bar">
              <button type="submit" className="primary">Save</button>
              {editing.name && <button type="button" className="danger" onClick={() => void remove()}>Delete</button>}
              {changed && <span className="soft">Not saved yet.</span>}
              <span role="status" className={result.good ? "good" : "bad"}>{result.text}</span>
            </div>
          </form>
        )}
      </main>
    </div>
  );
}
