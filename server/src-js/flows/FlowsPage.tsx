import { useCallback, useEffect, useState } from "react";

import { get, message, projectUrl, send } from "../ui/api";
import { PageTitle } from "../ui/PageTitle";
import { BlockList } from "./BlockList";
import { type Block, changed, type Check, type Flow, insert, move, saved, type Step } from "./model";
import { StepCard } from "./StepCard";
import "./style.css";

async function read<T>(url: string): Promise<T> {
  const response = await get(url);
  if (response.status === 401) {
    throw new Error("Open the address the server printed when it started, or press Check to give the token.");
  }
  if (!response.ok) throw new Error((await response.text()) || "The server answered " + response.status);
  return (await response.json()) as T;
}

interface Lists {
  blocks: Block[];
  flows: Flow[];
  projects: { name: string; error?: string | null }[];
}

const flowUrl = (name: string) => `/api/flows/${encodeURIComponent(name)}`;

export function FlowsPage() {
  const [lists, setLists] = useState<Lists>({ blocks: [], flows: [], projects: [] });
  const [problem, setProblem] = useState("");
  const [name, setName] = useState("");
  const [picked, setPicked] = useState(""); // the project
  const [steps, setSteps] = useState<Step[]>([]);
  const [loaded, setLoaded] = useState<Flow | null>(null); // the flow the steps came from
  const [loads, setLoads] = useState(0); // closes the settings of the flow before
  const [checks, setChecks] = useState<Record<string, Check>>({});
  const [result, setResult] = useState({ text: "", good: true });

  const { blocks, flows } = lists;
  const projects = lists.projects.filter((p) => !p.error);
  const project = projects.some((p) => p.name === picked) ? picked : projects[0]?.name ?? "";
  const title = (task: string) => blocks.find((b) => b.name === task)?.title || task;

  const say = (text: string, good = false) => setResult({ text, good });
  const reload = useCallback(async () => {
    try {
      const [blocks, flows, projects] = await Promise.all([
        read<Lists["blocks"]>("/api/blocks"), read<Lists["flows"]>("/api/flows"),
        read<Lists["projects"]>("/api/projects")]);
      setLists({ blocks, flows, projects });
      setProblem("");
    } catch (error) {
      setProblem(message(error));
    }
  }, []);
  useEffect(() => {
    void reload();
  }, [reload]);

  /** Anything which needs the token. The response, or null if it failed. */
  const request = async (method: string, url: string, body?: unknown): Promise<Response | null> => {
    const sent = await send(method, url, body);
    if (!sent) return null;
    if (sent.ok) return sent.response;
    say(sent.error);
    return null;
  };

  /** Every change makes the last check, and what was said, out of date. */
  const edit = (next: Step[]) => {
    setSteps(next);
    setChecks({});
    say("", true);
  };
  const add = (task: string, at: number) => edit(insert(steps, task, at));

  const dropped = (event: React.DragEvent, at: number) => {
    event.preventDefault();
    event.stopPropagation();
    const [kind, value] = event.dataTransfer.getData("text/plain").split(":");
    if (kind === "block" && value) add(value, at);
    if (kind === "step") edit(move(steps, Number(value), Math.min(at, steps.length - 1)));
  };

  const load = (flow: Flow | null) => {
    setLoaded(flow && { ...flow, steps: flow.steps.map(saved) });
    edit(flow ? flow.steps.map((s) => ({ ...s })) : []);
    setName(flow?.name ?? "");
    setLoads(loads + 1);
  };

  const check = async () => {
    if (!project) return say("Pick a project.");
    const response = await request("POST", "/api/flow-check", { project, steps: steps.map(saved) });
    if (!response) return;
    const found = (await response.json()) as Check[];
    setChecks(Object.fromEntries(found.map((c) => [c.task, c])));
    const wrong = found.filter((c) => c.problems.length).length;
    say(wrong ? `${wrong} of ${steps.length} steps cannot run on ${project}.` : `Ready to run on ${project}.`, !wrong);
  };

  const save = async (): Promise<boolean> => {
    const wanted = name.trim();
    if (!wanted) return say("Give the flow a name."), false;
    const existing = flows.find((f) => f.name === wanted);
    if (existing?.saved && loaded?.name !== wanted && !confirm(`Replace the saved flow "${wanted}"?`)) return false;
    if (!await request("PUT", flowUrl(wanted), { steps: steps.map(saved) })) return false;
    setLoaded({ name: wanted, saved: true, steps: steps.map(saved) });
    await reload();
    say("Saved.", true);
    return true;
  };

  const run = async () => {
    if (!project) return say("Pick a project.");
    const skip = steps.filter((s) => s.off).map((s) => s.task);
    const going = steps.filter((s) => !s.off).map((s) => title(s.task));
    if (!going.length) return say("Every step is switched off.");
    const unsaved = changed(loaded, name, steps);
    if (unsaved && !await save()) return;
    const flow = unsaved ? name.trim() : loaded!.name;
    if (!confirm(`Run "${flow}" on "${project}"?\n\nSteps: ${going.join(" → ")}`)) return;
    const url = `${projectUrl(project)}/flows/${encodeURIComponent(flow)}/run`;
    if (await request("POST", url, { skip })) say("Queued. Follow it on the status page.", true);
  };

  const remove = async () => {
    if (!loaded || !confirm(`Delete the flow "${loaded.name}"?`)) return;
    if (!await request("DELETE", flowUrl(loaded.name))) return;
    load(null);
    await reload();
    say("Deleted.", true);
  };

  return (
    <div className="page flows-page">
      <PageTitle title="Flows" href="/" link="Status and runs" />
      <p className="bad" role="alert">{problem}</p>
      <div className="bar">
        <label>Flow{" "}
          <select value={loaded?.name ?? ""} onChange={(e) => {
            const flow = flows.find((f) => f.name === e.target.value) ?? null;
            load(flow);
            if (flow?.error) say(flow.error);
          }}>
            <option value="">New flow</option>
            {flows.map((f) => (
              <option key={f.name} value={f.name}>
                {f.name + (f.saved ? "" : " (script library)") + (f.error ? " — has a mistake" : "")}
              </option>
            ))}
          </select>
        </label>
        <label>Name <input size={24} maxLength={60} value={name} onChange={(e) => setName(e.target.value)} /></label>
        <label>Project{" "}
          <select value={project} onChange={(e) => {
            setPicked(e.target.value);
            edit(steps);
          }}>
            {projects.map((p) => <option key={p.name} value={p.name}>{p.name}</option>)}
          </select>
        </label>
      </div>
      <div className="columns">
        <BlockList blocks={blocks} steps={steps} add={(task) => add(task, steps.length)} />
        <section id="flow-column">
          <h2>Steps, run from the top</h2>
          <ol>
            {steps.map((step, index) => (
              <StepCard key={`${loads} ${step.task}`} step={step} index={index} steps={steps} blocks={blocks}
                        check={checks[step.task]}
                        change={(next) => edit(steps.map((s, i) => (i === index ? next : s)))}
                        toggle={(off) => setSteps(steps.map((s, i) => (i === index ? { ...s, off } : s)))}
                        move={(to) => edit(move(steps, index, to))}
                        remove={() => edit(steps.filter((_, i) => i !== index))}
                        drop={(event) => dropped(event, index)} />
            ))}
          </ol>
          <div className="drop soft" onDragOver={(e) => e.preventDefault()}
               onDrop={(e) => dropped(e, steps.length)}>
            Add a block with + or drag it here.
          </div>
          <div className="bar">
            <button disabled={!steps.length} onClick={() => void check()}>Check</button>
            <button disabled={!steps.length} onClick={() => void save()}>Save</button>
            <button disabled={!steps.length} onClick={() => void run()}>Run</button>
            <button disabled={!flows.find((f) => f.name === loaded?.name)?.saved}
                    onClick={() => void remove()}>Delete</button>
            <span role="status" className={result.good ? "good" : "bad"}>{result.text}</span>
          </div>
        </section>
      </div>
    </div>
  );
}
