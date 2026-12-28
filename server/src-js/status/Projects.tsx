import { useState } from "react";

import { projectUrl, read } from "../ui/api";
import { ask, tell } from "../ui/dialog";
import type { Act } from "./actions";
import { Changes } from "../ui/Changes";
import { mayRun } from "../ui/runQuestion";
import { useNames } from "./titles";
import type { Chain, Project, SavedFlow, Task } from "./types";

interface Props {
  project: Project;
  busy: string[]; // names of the runs queued or running
  act: Act;
  flows: SavedFlow[];
  inSession: boolean;
}

function TaskRow({ project, task, busy, act }: Props & { task: Task }) {
  const title = task.title || task.name;
  const names = useNames();
  const run = async () => {
    const warning = busy.includes(`${project.name}: ${task.name}`) ? "It is ALREADY queued or running." : "";
    const plan = {
      project: project.name, steps: [{ task: task.name }], title: `Run "${title}" on "${project.name}"?`,
      confirm: "Run", warning, name: () => title,
    };
    if (await mayRun(plan)) void act(`${projectUrl(project.name)}/tasks/${encodeURIComponent(task.name)}/run`);
  };
  return (
    <li className="line">
      <div className="row">
        <span>{title} {names.changes([task.name]) && <Changes />}</span>
        {task.error ? <span className="error">error</span> : <button onClick={run}>Run</button>}
      </div>
      {task.error && <pre className="error">{task.error}</pre>}
    </li>
  );
}

function ChainRow({ project, chain, busy, act }: Props & { chain: Chain }) {
  const [skipped, setSkipped] = useState<number[]>([]); // places in the chain, as a task may be in it twice
  const names = useNames();
  const run = async () => {
    const skip = chain.tasks.flatMap((_, i) => (skipped.includes(i) ? [i + 1] : []));
    const steps = chain.tasks.filter((_, i) => !skipped.includes(i));
    if (!steps.length) return tell("Every step is switched off.");
    const running = steps.some((name) => busy.includes(`${project.name}: ${name}`));
    const plan = {
      project: project.name, steps: steps.map((task) => ({ task })), title: `Run "${chain.name}" on "${project.name}"?`,
      confirm: "Run flow", name: names.title, warning: running ? "Some of it is ALREADY queued or running." : "",
    };
    if (await mayRun(plan)) {
      void act(`${projectUrl(project.name)}/chains/${encodeURIComponent(chain.name)}/run`, { skip });
    }
  };
  return (
    <li className="line">
      <div className="row">
        <span>Flow: {chain.name} <span className="soft">library</span> {names.changes(chain.tasks) && <Changes />}</span>
        {chain.error ? <span className="error">error</span> : <button onClick={run}>Run flow</button>}
      </div>
      {chain.error ? <pre className="error">{chain.error}</pre> : (
        <div className="soft">
          Steps to run:{" "}
          {chain.tasks.map((name, i) => (
            <label key={i}>
              <input type="checkbox" checked={!skipped.includes(i)}
                     onChange={(e) => setSkipped(e.target.checked
                       ? skipped.filter((s) => s !== i) : [...skipped, i])} />
              {` ${names.title(name)}  `}
            </label>
          ))}
        </div>
      )}
    </li>
  );
}

function FlowRow({ project, flow, act }: Props & { flow: SavedFlow }) {
  const names = useNames();
  const run = async () => {
    const plan = {
      project: project.name, steps: flow.steps, title: `Run "${flow.name}" on "${project.name}"?`, confirm: "Run flow",
      name: names.title,
    };
    if (await mayRun(plan)) {
      void act(`${projectUrl(project.name)}/flows/${encodeURIComponent(flow.name)}/run`, { skip: [] });
    }
  };
  return (
    <li className="line">
      <div className="row">
        <span>Flow: <a href={`/flows?flow=${encodeURIComponent(flow.name)}&project=${encodeURIComponent(project.name)}`}>{flow.name}</a> {names.changes(flow.steps.map((s) => s.task)) && <Changes />}</span>
        {flow.error ? <span className="error">error</span> : <button onClick={run}>Run flow</button>}
      </div>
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
    <li className="line">
      <details open={props.open}>
        <summary>
          <strong>{project.name}</strong> {project.error && <span className="error">error</span>}
        </summary>
        <div className="soft path">{project.root ? `Revit ${project.revit_version} · ${project.root}` : ""}</div>
        <div className="bar">
          {!project.error && (
            <button disabled={props.inSession} title={props.inSession ? "A session is open already" : undefined}
                    onClick={startSession}>Live session…</button>
          )}
          <a href={`/settings?project=${encodeURIComponent(project.name)}`}>Settings</a>
        </div>
        {project.error && <pre className="error">{project.error}</pre>}
        <ul>
          {project.tasks.map((task) => <TaskRow key={task.name} {...props} task={task} />)}
          {project.chains.map((chain) => <ChainRow key={"chain " + chain.name} {...props} chain={chain} />)}
          {!project.error && props.flows.map((flow) => <FlowRow key={"flow " + flow.name} {...props} flow={flow} />)}
        </ul>
      </details>
    </li>
  );
}
