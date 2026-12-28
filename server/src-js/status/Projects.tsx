import { useState } from "react";

import { projectUrl, read } from "../ui/api";
import { ask, confirmed, tell } from "../ui/dialog";
import type { Act } from "./actions";
import type { Chain, Project, Task } from "./types";

interface Props {
  project: Project;
  busy: string[]; // names of the runs queued or running
  act: Act;
}

function TaskRow({ project, task, busy, act }: Props & { task: Task }) {
  const run = async () => {
    const warning = busy.includes(`${project.name}: ${task.name}`) ? "It is ALREADY queued or running.\n\n" : "";
    const body = `${warning}Files: ${task.files}\nScripts: ${task.scripts.join(", ")}`;
    if (await confirmed({ title: `Run "${task.name}" on "${project.name}"?`, body, confirm: "Run" })) {
      void act(`${projectUrl(project.name)}/tasks/${encodeURIComponent(task.name)}/run`);
    }
  };
  return (
    <li>
      <div className="row">
        <span>{task.name}</span>
        {task.error ? <span className="error">error</span> : <button onClick={run}>Run</button>}
      </div>
      {task.error && <pre className="error">{task.error}</pre>}
    </li>
  );
}

function ChainRow({ project, chain, busy, act }: Props & { chain: Chain }) {
  const [skipped, setSkipped] = useState<number[]>([]); // places in the chain, as a task may be in it twice
  const run = async () => {
    const skip = chain.tasks.flatMap((_, i) => (skipped.includes(i) ? [i + 1] : []));
    const steps = chain.tasks.filter((_, i) => !skipped.includes(i));
    if (!steps.length) return tell("Every step is switched off.");
    const running = steps.some((name) => busy.includes(`${project.name}: ${name}`));
    const warning = running ? "Some of it is ALREADY queued or running.\n\n" : "";
    const body = `${warning}Steps: ${steps.join(" → ")}`;
    if (await confirmed({ title: `Run "${chain.name}" on "${project.name}"?`, body, confirm: "Run chain" })) {
      void act(`${projectUrl(project.name)}/chains/${encodeURIComponent(chain.name)}/run`, { skip });
    }
  };
  return (
    <li>
      <div className="row">
        <span>Chain: {chain.name}</span>
        {chain.error ? <span className="error">error</span> : <button onClick={run}>Run chain</button>}
      </div>
      {chain.error ? <pre className="error">{chain.error}</pre> : (
        <div className="soft">
          Steps to run:{" "}
          {chain.tasks.map((name, i) => (
            <label key={i}>
              <input type="checkbox" checked={!skipped.includes(i)}
                     onChange={(e) => setSkipped(e.target.checked
                       ? skipped.filter((s) => s !== i) : [...skipped, i])} />
              {` ${name}  `}
            </label>
          ))}
        </div>
      )}
    </li>
  );
}

export function ProjectRow(props: Props & { open: boolean }) {
  const { project, act } = props;
  const startSession = async () => {
    // without the list, a path can still be typed
    const files = await read<string[]>(`${projectUrl(project.name)}/files`).catch(() => []);
    const file = (await ask({
      title: `Live session on "${project.name}"`, body: `Revit opens one file of ${project.root} and waits for scripts.`,
      field: { label: `File, relative to that folder (${files.length} to choose from)`, options: files },
      confirm: "Open it",
    }))?.trim();
    if (file) void act(`${projectUrl(project.name)}/session`, { file });
  };
  return (
    <li>
      <details open={props.open}>
        <summary>
          <strong>{project.name}</strong> {project.error && <span className="error">error</span>}
        </summary>
        <div className="soft path">{project.root ? `Revit ${project.revit_version} · ${project.root}` : ""}</div>
        <div className="bar">
          {!project.error && <button onClick={startSession}>Live session…</button>}
          <a href={`/settings?project=${encodeURIComponent(project.name)}`}>Settings</a>
        </div>
        {project.error && <pre className="error">{project.error}</pre>}
        <ul>
          {project.tasks.map((task) => <TaskRow key={task.name} {...props} task={task} />)}
          {project.chains.map((chain) => <ChainRow key={"chain " + chain.name} {...props} chain={chain} />)}
        </ul>
      </details>
    </li>
  );
}
