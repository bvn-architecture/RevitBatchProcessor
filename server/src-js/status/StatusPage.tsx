import { useMemo, useState } from "react";

import { PageTitle } from "../ui/PageTitle";
import { act as actor } from "./actions";
import { Console, type Watched } from "./Console";
import { STATES, statusUrl, type When } from "./filter";
import { fileName, words } from "./format";
import { ProjectRow } from "./Projects";
import { CancelButton, Current, RecentRun, type ShowConsole } from "./Runs";
import { Session } from "./Session";
import "./style.css";
import { useStatus } from "./useStatus";

export function StatusPage() {
  const [when, setWhen] = useState<When>("on");
  const [day, setDay] = useState("");
  const [state, setState] = useState("");
  const { status, projects, problem, refresh } = useStatus(statusUrl(when, day, state));
  const act = useMemo(() => actor(() => void refresh()), [refresh]);
  // `key` starts the console over when it is asked for again
  const [console_, setConsole] = useState<{ key: number; watched: Watched } | null>(null);

  const show: ShowConsole = (run, log) => setConsole((shown) => ({
    key: (shown?.key ?? 0) + 1,
    watched: typeof log === "string"
      ? { run: run.id, log, title: `${run.task}, ${log === "list" ? "file list" : "after scripts"}` }
      : { run: run.id, log: `files/${run.files.findIndex((f) => f.path === log.path)}`, title: fileName(log.path) },
  }));

  const waiting = status ? [...status.running, ...status.queued] : [];
  const busy = waiting.map((r) => r.task);
  const session = waiting.find((r) => r.session);
  const sessionScriptSent = () => {
    const file = session?.files.find((f) => f.log_folder);
    if (session && file && console_?.watched.run !== session.id) show(session, file);
  };

  return (
    <div className="page status-page">
      <PageTitle title="Revit batch tasks" href="/flows" link="Flow builder" />
      <p className="bad" role="alert">{problem}</p>
      {session && <Session run={session} act={act} started={sessionScriptSent} />}
      {projects && (
        <section>
          <div className="row"><h2>Projects</h2><a href="/settings">Project settings</a></div>
          <ul>
            {projects.length
              ? projects.map((p) => <ProjectRow key={p.name} project={p} busy={busy} act={act} />)
              : <li className="soft">There are no project files yet.</li>}
          </ul>
        </section>
      )}
      <div className="row">
        <h2>Now running</h2>
        {status && <span className="soft">Revit: {status.revit.in_use} of {status.revit.limit} in use</span>}
      </div>
      {status?.running.map((run) => (
        <div key={run.id} className="card"><Current run={run} act={act} show={show} /></div>
      ))}
      {!status?.running.length
        && <div className="card soft">{status ? "Nothing is running." : "Loading…"}</div>}
      {console_ && <Console key={console_.key} watched={console_.watched} close={() => setConsole(null)} />}
      <h2>Queued</h2>
      <ul>
        {status && (status.queued.length
          ? status.queued.map((r) => (
            <li key={r.id} className="row">
              <span>{r.task} <span className="soft">{r.waiting && `waiting for ${r.waiting}`}</span></span>
              <CancelButton run={r} act={act} />
            </li>))
          : <li className="soft">The queue is empty.</li>)}
      </ul>
      <h2>Recent</h2>
      <div className="filter">
        <label>
          Status{" "}
          <select value={state} onChange={(e) => setState(e.target.value)}>
            <option value="">any</option>
            {STATES.map((s) => <option key={s} value={s}>{words(s)}</option>)}
          </select>
        </label>
        <label>
          Run{" "}
          <select value={when} onChange={(e) => setWhen(e.target.value as When)}>
            <option value="on">on</option>
            <option value="after">after</option>
            <option value="before">before</option>
          </select>
        </label>
        <input type="date" aria-label="Day" value={day} onChange={(e) => setDay(e.target.value)} />
        {(day || state) && <button onClick={() => { setDay(""); setState(""); }}>Show latest</button>}
      </div>
      <ul>
        {status && (status.recent.length
          ? status.recent.map((r) => <RecentRun key={r.id} run={r} act={act} show={show} />)
          : <li className="soft">{day || state ? "No finished runs match." : "No runs yet."}</li>)}
        {status && status.not_shown > 0 && <li className="soft">{status.not_shown} older runs are not shown.</li>}
      </ul>
    </div>
  );
}
