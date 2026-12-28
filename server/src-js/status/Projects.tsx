import { useState } from "react";

import { projectUrl } from "../ui/api";
import type { Act } from "./actions";
import type { Chain, Project, Task } from "./types";

interface Props {
  project: Project;
  busy: string[]; // names of the runs queued or running
  act: Act;
}

function TaskRow({ project, task, busy, act }: Props & { task: Task }) {
  const run = () => {
    const warning = busy.includes(`${project.name}: ${task.name}`) ? "It is ALREADY queued or running.\n\n" : "";
    if (confirm(`${warning}Run "${task.name}" on "${project.name}"?\n\n`
      + `Files: ${task.files}\nScripts: ${task.scripts.join(", ")}`)) {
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
  const run = () => {
    const skip = chain.tasks.flatMap((_, i) => (skipped.includes(i) ? [i + 1] : []));
    const steps = chain.tasks.filter((_, i) => !skipped.includes(i));
    if (!steps.length) return alert("Every step is switched off.");
    const running = steps.some((name) => busy.includes(`${project.name}: ${name}`));
    const warning = running ? "Some of it is ALREADY queued or running.\n\n" : "";
    if (confirm(`${warning}Run "${chain.name}" on "${project.name}"?\n\nSteps: ${steps.join(" → ")}`)) {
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
  const startSession = () => {
    const file = (prompt(`Open which file of "${project.name}"? Relative to ${project.root}`) || "").trim();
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
