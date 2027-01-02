import { useCallback, useEffect, useState } from "react";

import { message, projectUrl, read, send } from "../ui/api";
import { mayLoseChanges } from "../ui/dialog";
import { Header } from "../ui/Header";
import { openAll } from "../ui/Section";
import { type Chain, emptyForm, type Form, missing, mistake, type Project, type Task, toForm, toProject } from "./model";
import { ChainsSection, FilesSection, ProjectSection, TasksSection, ValuesSection } from "./sections";

interface Answer {
  project: Project;
  revision: string;
  problems: string[];
}

interface Options {
  projects: { name: string; error?: string | null }[];
  tasks: Task[];
  chains: Chain[];
  scripts: string[];
}

interface Editing {
  /** null for a new project, whose name is not settled yet. */
  name: string | null;
  revision: string | null;
  form: Form;
  problems: string[];
  /** The form as it was loaded or saved, to tell whether it has been changed. */
  kept: string;
}

const NONE: Options = { projects: [], tasks: [], chains: [], scripts: [] };

const loaded = (name: string, answer: Answer): Editing => {
  const form = toForm(answer.project);
  return { name, revision: answer.revision, form, problems: answer.problems, kept: JSON.stringify(form) };
};

const showInAddress = (name: string | null) =>
  history.replaceState(null, "", name ? `/settings?project=${encodeURIComponent(name)}` : "/settings");

export function SettingsPage() {
  const [options, setOptions] = useState<Options>(NONE);
  const [editing, setEditing] = useState<Editing | null>(null);
  const [newName, setNewName] = useState("");
  // goes up when another project is opened, so that which sections are open does not carry over
  const [shown, setShown] = useState(0);
  const [problem, setProblem] = useState("");
  const [result, setResult] = useState({ text: "", good: true });

  const changed = !!editing && JSON.stringify(editing.form) !== editing.kept;

  const loadOptions = useCallback(async () => {
    try {
      const [projects, tasks, flows, scripts] = await Promise.all([
        read<Options["projects"]>("/api/projects"), read<Task[]>("/api/blocks"),
        read<{ name: string; saved: boolean; error?: string | null; steps: { task: string }[] }[]>("/api/flows"),
        read<string[]>("/api/library/scripts")]);
      // a project lists the library's chains, not the flows saved on the page
      const chains = flows.filter((f) => !f.saved).map((f) => ({ name: f.name, error: f.error ?? null, tasks: f.steps.map((s) => s.task) }));
      setOptions({ projects, tasks, chains, scripts });
      setProblem("");
    } catch (error) {
      setProblem(message(error));
    }
  }, []);

  const open = useCallback(async (name: string) => {
    try {
      const answer = await read<Answer>(`${projectUrl(name)}/settings`);
      setEditing(loaded(name, answer));
      setShown((n) => n + 1);
      setResult({ text: "", good: true });
      showInAddress(name);
      setProblem("");
    } catch (error) {
      setProblem(message(error));
    }
  }, []);

  useEffect(() => {
    void loadOptions();
    const asked = new URLSearchParams(location.search).get("project");
    if (asked) void open(asked);
  }, [loadOptions, open]);

  useEffect(() => {
    if (!changed) return;
    const warn = (event: BeforeUnloadEvent) => event.preventDefault();
    addEventListener("beforeunload", warn);
    return () => removeEventListener("beforeunload", warn);
  }, [changed]);

  const mayLeave = async () => !changed || await mayLoseChanges();

  const startNew = async () => {
    if (!await mayLeave()) return;
    const form = emptyForm();
    setEditing({ name: null, revision: null, form, problems: [], kept: JSON.stringify(form) });
    setNewName("");
    setShown((n) => n + 1);
    setResult({ text: "", good: true });
    showInAddress(null);
  };

  const change = (part: Partial<Form>) => {
    setEditing((now) => now && { ...now, form: { ...now.form, ...part } });
    setResult({ text: "", good: true });
  };

  const save = async () => {
    if (!editing) return;
    const name = editing.name ?? newName.trim();
    const wrong = !name ? "Give the project a name." : mistake(editing.form);
    if (wrong) {
      openAll(true); // what is wrong may be in a closed section
      return setResult({ text: wrong, good: false });
    }
    const body = { project: toProject(editing.form), ...(editing.revision ? { revision: editing.revision } : {}) };
    const sent = await send("PUT", `${projectUrl(name)}/settings`, body);
    if (!sent) return;
    if (!sent.ok) return setResult({ text: sent.error, good: false });
    const answer = (await sent.response.json()) as Answer;
    setEditing(loaded(name, answer));
    setResult({ text: "Saved.", good: true });
    showInAddress(name);
    void loadOptions();
  };

  const lacking = editing ? missing(editing.form, options.tasks, options.chains) : { files: [], values: [] };
  const warning = (kind: "task" | "chain") => editing?.problems.filter((p) => p.startsWith(kind + " ")).join("\n") || undefined;

  return (
    <div className="page editor-page">
      <Header title="Project settings" />
      <p className="bad" role="alert">{problem}</p>
      <main className="columns">
        <nav>
          <h2>Projects</h2>
          <ul>
            {options.projects.map((p) => (
              <li key={p.name}>
                <button type="button" aria-current={editing?.name === p.name} className={p.error ? "bad" : ""}
                        title={p.error ?? undefined}
                        onClick={async () => { if (await mayLeave()) void open(p.name); }}>{p.name}</button>
              </li>
            ))}
          </ul>
          <button type="button" onClick={() => void startNew()}>+ new project</button>
        </nav>
        {!editing ? <p className="soft">Choose a project, or make a new one.</p> : (
          <form autoComplete="off" onSubmit={(e) => { e.preventDefault(); void save(); }}>
            {editing.name
              ? <h2 className="name">{editing.name}</h2>
              : <label className="name">Name <input maxLength={60} value={newName}
                                                    onChange={(e) => setNewName(e.target.value)} /></label>}
            {!!editing.problems.length && (
              <ul className="problems bad">{editing.problems.map((p) => (
                <li key={p} className="path">{p.replace(/^task /, "Block ").replace(/^chain /, "Library flow ")}</li>
              ))}</ul>
            )}
            <div className="bar">
              <button type="button" className="link" onClick={() => openAll(true)}>Expand all</button>
              <button type="button" className="link" onClick={() => openAll(false)}>Collapse all</button>
            </div>
            <div key={shown}>
              <ProjectSection form={editing.form} change={change} />
              <FilesSection form={editing.form} change={change} scripts={options.scripts} wanted={lacking.files} />
              <ValuesSection form={editing.form} change={change} wanted={lacking.values} />
              <TasksSection form={editing.form} change={change} tasks={options.tasks} warn={warning("task")} />
              <ChainsSection form={editing.form} change={change} chains={options.chains} warn={warning("chain")} />
            </div>
            <div className="bar">
              <button type="submit" className="primary">Save</button>
              {changed && <span className="soft">Not saved yet.</span>}
              <span role="status" className={result.good ? "good" : "bad"}>{result.text}</span>
            </div>
          </form>
        )}
      </main>
    </div>
  );
}
