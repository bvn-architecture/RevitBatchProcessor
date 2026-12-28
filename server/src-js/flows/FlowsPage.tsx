import { useCallback, useEffect, useState } from "react";

import { message, projectUrl, read, send } from "../ui/api";
import { confirmed, mayLoseChanges } from "../ui/dialog";
import { Header } from "../ui/Header";
import { BlockList } from "./BlockList";
import { type Block, changed, type Check, type Flow, insert, move, onPage, saved, type Step, unsaved } from "./model";
import { StepCard } from "./StepCard";
import "./style.css";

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
  const [checks, setChecks] = useState<Check[]>([]); // one for each step, in order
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

  const dirty = unsaved(loaded, name, steps);
  useEffect(() => {
    if (!dirty) return;
    const warn = (event: BeforeUnloadEvent) => event.preventDefault();
    addEventListener("beforeunload", warn);
    return () => removeEventListener("beforeunload", warn);
  }, [dirty]);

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
    setChecks([]);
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
    edit(flow ? flow.steps.map(onPage) : []);
    setName(flow?.name ?? "");
    setLoads(loads + 1);
  };

  const check = async () => {
    if (!project) return say("Pick a project.");
    const response = await request("POST", "/api/flow-check", { project, steps: steps.map(saved) });
    if (!response) return;
    const found = (await response.json()) as Check[];
    setChecks(found);
    const wrong = found.filter((c) => c.problems.length).length;
    say(wrong ? `${wrong} of ${steps.length} steps cannot run on ${project}.` : `Ready to run on ${project}.`, !wrong);
  };

  const save = async (): Promise<boolean> => {
    const wanted = name.trim();
    if (!wanted) return say("Give the flow a name."), false;
    const existing = flows.find((f) => f.name === wanted);
    if (existing?.saved && loaded?.name !== wanted
        && !await confirmed({ title: `Replace the saved flow "${wanted}"?`, confirm: "Replace", danger: true })) {
      return false;
    }
    if (!await request("PUT", flowUrl(wanted), { steps: steps.map(saved) })) return false;
    setLoaded({ name: wanted, saved: true, steps: steps.map(saved) });
    await reload();
    say("Saved.", true);
    return true;
  };

  const run = async () => {
    if (!project) return say("Pick a project.");
    const skip = steps.flatMap((s, i) => (s.off ? [i + 1] : [])); // by number, from 1
    const going = steps.filter((s) => !s.off).map((s) => title(s.task));
    if (!going.length) return say("Every step is switched off.");
    const edited = changed(loaded, name, steps);
    const flow = edited ? name.trim() : loaded!.name;
    if (!flow) return say("Give the flow a name.");
    // asked before anything is saved, so that saying no leaves the saved flow as it was
    const what = edited ? `Save "${flow}" and run it` : `Run "${flow}"`;
    const question = { title: `${what} on "${project}"?`, body: `Steps: ${going.join(" → ")}`, confirm: what };
    if (!await confirmed({ ...question, confirm: edited ? "Save and run" : "Run" })) return;
    if (edited && !await save()) return;
    const url = `${projectUrl(project)}/flows/${encodeURIComponent(flow)}/run`;
    if (await request("POST", url, { skip })) say("Queued. Follow it on the status page.", true);
  };

  const remove = async () => {
    if (!loaded) return;
    if (!await confirmed({ title: `Delete the flow "${loaded.name}"?`, confirm: "Delete", danger: true })) return;
    if (!await request("DELETE", flowUrl(loaded.name))) return;
    load(null);
    await reload();
    say("Deleted.", true);
  };

  return (
    <div className="page flows-page">
      <Header title="Flows" />
      <p className="bad" role="alert">{problem}</p>
      <div className="bar">
        <label>Flow{" "}
          <select value={loaded?.name ?? ""} onChange={async (e) => {
            const flow = flows.find((f) => f.name === e.target.value) ?? null;
            if (dirty && !await mayLoseChanges()) return;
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
        {dirty && <span className="soft">Not saved yet.</span>}
        {project && <a href={`/settings?project=${encodeURIComponent(project)}`}>Its settings</a>}
      </div>
      <div className="columns">
        <BlockList blocks={blocks} steps={steps} add={(task) => add(task, steps.length)} />
        <section id="flow-column">
          <h2>Steps, run from the top</h2>
          <ol>
            {steps.map((step, index) => (
              <StepCard key={`${loads} ${step.key}`} step={step} index={index} steps={steps} blocks={blocks}
                        check={checks[index]}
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
            <button className="primary" disabled={!steps.length} onClick={() => void run()}>Run</button>
            <button className="danger" disabled={!flows.find((f) => f.name === loaded?.name)?.saved}
                    onClick={() => void remove()}>Delete</button>
            <span role="status" className={result.good ? "good" : "bad"}>{result.text}</span>
          </div>
        </section>
      </div>
    </div>
  );
}
