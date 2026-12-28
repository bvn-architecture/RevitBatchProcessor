import { useCallback, useEffect, useRef, useState } from "react";

import { message, projectUrl, read, send } from "../ui/api";
import { confirmed, mayLoseChanges } from "../ui/dialog";
import { Header } from "../ui/Header";
import { mayRun } from "../ui/runQuestion";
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

const FIELDS = "input, select, textarea, button, summary, [tabindex]";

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
  const [past, setPast] = useState<Step[][]>([]); // the steps before each change, for undo
  const [queued, setQueued] = useState(false);

  const { blocks, flows } = lists;
  const projects = lists.projects.filter((p) => !p.error);
  const project = projects.some((p) => p.name === picked) ? picked : projects[0]?.name ?? "";
  const title = (task: string) => blocks.find((b) => b.name === task)?.title || task;

  const say = (text: string, good = false) => {
    setResult({ text, good });
    setQueued(false);
  };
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

  // once the lists are there, open what the address names
  const [asked] = useState(() => new URLSearchParams(location.search));
  const opened = useRef(false);
  useEffect(() => {
    if (opened.current || !lists.flows.length) return;
    opened.current = true;
    setPicked(asked.get("project") ?? "");
    const flow = lists.flows.find((f) => f.name === asked.get("flow"));
    if (flow) load(flow);
  });
  useEffect(() => {
    if (!opened.current) return;
    const query = new URLSearchParams({ ...(loaded ? { flow: loaded.name } : {}), ...(project ? { project } : {}) });
    history.replaceState(null, "", `/flows?${query}`);
  }, [loaded, project]);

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
    if (next !== steps) setPast((before) => [...before.slice(-49), steps]);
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

  const undo = () => {
    const before = past[past.length - 1];
    if (!before) return;
    setPast(past.slice(0, -1));
    setSteps(before);
    setChecks([]);
    say("Undone.", true);
  };

  const load = (flow: Flow | null) => {
    setLoaded(flow && { ...flow, steps: flow.steps.map(saved) });
    edit(flow ? flow.steps.map(onPage) : []);
    setName(flow?.name ?? "");
    setLoads(loads + 1);
    setPast([]);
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

  /** Checked first: nothing is saved or queued if a step cannot run, or the person says no. */
  const run = async () => {
    if (!project) return say("Pick a project.");
    const skip = steps.flatMap((s, i) => (s.off ? [i + 1] : [])); // by number, from 1
    const going = steps.filter((s) => !s.off);
    if (!going.length) return say("Every step is switched off.");
    const edited = changed(loaded, name, steps);
    const flow = edited ? name.trim() : loaded!.name;
    if (!flow) return say("Give the flow a name.");
    const plan = {
      project, steps: going.map(saved), name: title,
      title: `${edited ? `Save "${flow}" and run it` : `Run "${flow}"`} on "${project}"?`,
      confirm: edited ? "Save and run" : "Run",
    };
    // what the check says belongs beside the steps it was asked about
    const beside = (found: Check[]) => {
      let next = 0;
      setChecks(steps.map((s) => (s.off ? { task: s.task, preview: [], problems: [] } : found[next++]!)));
    };
    if (!await mayRun(plan, beside)) return;
    if (edited && !await save()) return;
    const url = `${projectUrl(project)}/flows/${encodeURIComponent(flow)}/run`;
    if (await request("POST", url, { skip })) {
      say("Queued.", true);
      setQueued(true);
    }
  };

  // Ctrl+S saves once the field being typed in has been taken, which needs a new draw of the page
  const [saveKey, setSaveKey] = useState<{ at: number } | null>(null); // the field's place
  useEffect(() => {
    if (!saveKey) return;
    setSaveKey(null);
    if (steps.length) void save();
    // by place, as a field which gave its value is drawn anew
    document.querySelectorAll<HTMLElement>(FIELDS)[saveKey.at]?.focus();
  }, [saveKey]);

  // no list of dependencies: the keys act on the page as it is now
  useEffect(() => {
    const keys = (event: KeyboardEvent) => {
      if (!(event.ctrlKey || event.metaKey) || document.querySelector("dialog")) return;
      const key = event.key.toLowerCase();
      if (key === "s") {
        event.preventDefault();
        const field = document.activeElement;
        const at = [...document.querySelectorAll(FIELDS)].indexOf(field!);
        // a field gives its value when it is left
        if (field instanceof HTMLElement) field.blur();
        setSaveKey({ at });
      }
      // in a field it is the field's own undo
      const typing = event.target instanceof HTMLElement && event.target.matches("input:not([type=checkbox]), textarea");
      if (key === "z" && !typing) {
        event.preventDefault();
        undo();
      }
    };
    addEventListener("keydown", keys);
    return () => removeEventListener("keydown", keys);
  });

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
                {f.name + (f.saved ? "" : " (library)") + (f.error ? " — has a mistake" : "")}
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
      <main className="columns">
        <BlockList blocks={blocks} steps={steps} add={(task) => add(task, steps.length)} />
        <section id="flow-column">
          <h2>Steps, run from the top</h2>
          <ol>
            {steps.map((step, index) => (
              <StepCard key={`${loads} ${step.key}`} step={step} index={index} steps={steps} blocks={blocks}
                        check={checks[index]}
                        change={(next) => edit(steps.map((s, i) => (i === index ? next : s)))}
                        toggle={(off) => {
                          setPast([...past, steps]);
                          setSteps(steps.map((s, i) => (i === index ? { ...s, off } : s)));
                        }}
                        move={(to) => edit(move(steps, index, to))}
                        remove={() => {
                          edit(steps.filter((_, i) => i !== index));
                          say(`Removed ${title(step.task)}.`, true);
                        }}
                        drop={(event) => dropped(event, index)} />
            ))}
          </ol>
          <div className="drop soft" onDragOver={(e) => e.preventDefault()}
               onDrop={(e) => dropped(e, steps.length)}>
            {steps.length ? "Add a block with + or drag it here." : (
              <>
                A flow runs blocks from the top. Add one with + or drag it here, then Check, Save or Run.{" "}
                <a href="/help">How it works</a>
              </>
            )}
          </div>
          <div className="bar actions">
            <button disabled={!past.length} title="Ctrl+Z" onClick={undo}>Undo</button>
            <button disabled={!steps.length} onClick={() => void check()}>Check</button>
            <button disabled={!steps.length} title="Ctrl+S" onClick={() => void save()}>Save</button>
            <button className="primary" disabled={!steps.length} onClick={() => void run()}>Run</button>
            <button className="danger" disabled={!flows.find((f) => f.name === loaded?.name)?.saved}
                    onClick={() => void remove()}>Delete</button>
            <span role="status" className={result.good ? "good" : "bad"}>{result.text}</span>
            {queued && <a href="/">Follow it on the status page</a>}
            {loaded && !loaded.saved && (
              <span className="soft">A library flow: saving makes your own copy.</span>
            )}
          </div>
        </section>
      </main>
    </div>
  );
}
