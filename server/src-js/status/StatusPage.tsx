import { useEffect, useMemo, useState } from "react";

import { PageTitle } from "../ui/PageTitle";
import { act as actor } from "./actions";
import { Console, type Watched } from "./Console";
import { STATES, statusUrl, type When } from "./filter";
import { clock, fileName, words } from "./format";
import { ProjectRow } from "./Projects";
import { CancelButton, Current, RecentRun, type ShowConsole } from "./Runs";
import { outcome, tabTitle } from "./summary";
import { Session } from "./Session";
import "./style.css";
import { useStatus } from "./useStatus";

export function StatusPage() {
  const [day, setDay] = useState("");
  const [from, setFrom] = useState<When>("on");
  const [state, setState] = useState("");
  const [onlyBad, setOnlyBad] = useState(false);
  const { status, projects, problem, seen, refresh } = useStatus(statusUrl(from, day, state));
  const [notice, setNotice] = useState({ text: "", at: 0 });
  const act = useMemo(() => actor(() => void refresh(), (text) => setNotice({ text, at: Date.now() })), [refresh]);
  // `key` starts the console over when it is asked for again
  const [console_, setConsole] = useState<{ key: number; watched: Watched } | null>(null);

  useEffect(() => {
    const timer = setTimeout(() => setNotice({ text: "", at: 0 }), 6000);
    return () => clearTimeout(timer);
  }, [notice.at]);
  useEffect(() => {
    document.title = tabTitle(status?.running ?? []);
  }, [status]);

  const show: ShowConsole = (run, log) => setConsole((shown) => ({
    key: (shown?.key ?? 0) + 1,
    watched: typeof log === "string"
      ? { run: run.id, log, title: `${run.task}, ${log === "list" ? "file list" : "after scripts"}` }
      : { run: run.id, log: `files/${run.files.findIndex((f) => f.path === log.path)}`, title: fileName(log.path) },
  }));
  /** The open log, for the run it belongs to; it is drawn beside what was clicked. */
  const consoleOf = (run: string) => console_?.watched.run === run
    && <Console key={console_.key} watched={console_.watched} close={() => setConsole(null)} />;

  const waiting = status ? [...status.running, ...status.queued] : [];
  const busy = waiting.map((r) => r.task);
  const session = waiting.find((r) => r.session);
  const sessionScriptSent = () => {
    const file = session?.files.find((f) => f.log_folder);
    if (session && file && console_?.watched.run !== session.id) show(session, file);
  };

  const unsuccessful = status?.recent.filter((r) => outcome(r).bad) ?? [];
  const recent = onlyBad ? unsuccessful : status?.recent ?? [];
  // e.g. filtered away while its log is open
  const elsewhere = console_ && status
    && ![...status.running, ...recent].some((r) => r.id === console_.watched.run);

  return (
    <div className="page status-page">
      <PageTitle title="Revit batch tasks" href="/flows" link="Flow builder" />
      {problem && (
        <p className="banner bad" role="alert">
          {problem}{seen > 0 && ` Showing how things were at ${clock(seen)}.`}
        </p>
      )}
      <p className="notice" role="status">{notice.text}</p>
      {session && <Session run={session} act={act} started={sessionScriptSent} />}
      <div className="columns">
        <main className={problem && seen ? "stale" : ""}>
          <div className="row">
            <h2>Now running</h2>
            {status && <span className="soft">Revit: {status.revit.in_use} of {status.revit.limit} in use</span>}
          </div>
          {status?.running.map((run) => (
            <div key={run.id} className="card">
              <Current run={run} act={act} show={show} console={consoleOf(run.id)} />
            </div>
          ))}
          {!status?.running.length && (
            <div className="card soft">{status ? "Nothing is running." : problem ? "Nothing to show." : "Loading…"}</div>
          )}
          {!!status?.queued.length && (
            <>
              <h2>Queued</h2>
              <ul>
                {status.queued.map((r) => (
                  <li key={r.id} className="row">
                    <span>{r.task} <span className="soft">{r.waiting && `waiting for ${r.waiting}`}</span></span>
                    <CancelButton run={r} act={act} />
                  </li>
                ))}
              </ul>
            </>
          )}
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
              <select value={from} onChange={(e) => setFrom(e.target.value as When)}>
                <option value="on">on</option>
                <option value="after">after</option>
                <option value="before">before</option>
              </select>
            </label>
            <input type="date" aria-label="Day" value={day} onChange={(e) => setDay(e.target.value)} />
            {(!!unsuccessful.length || onlyBad) && (
              <label className="bad">
                <input type="checkbox" checked={onlyBad} onChange={(e) => setOnlyBad(e.target.checked)} />{" "}
                Only unsuccessful ({unsuccessful.length})
              </label>
            )}
            {(day || state || onlyBad) && (
              <button onClick={() => { setDay(""); setState(""); setOnlyBad(false); }}>Show latest</button>
            )}
          </div>
          {elsewhere && console_ && consoleOf(console_.watched.run)}
          <ul>
            {recent.map((r) => {
              const watching = console_?.watched.run === r.id ? console_.watched.log : null;
              return (
                <RecentRun key={r.id} run={r} act={act} show={show} watching={watching} console={consoleOf(r.id)} />
              );
            })}
            {status && !recent.length
              && <li className="soft">{day || state || onlyBad ? "No finished runs match." : "No runs yet."}</li>}
            {status && status.not_shown > 0 && <li className="soft">{status.not_shown} older runs are not shown.</li>}
          </ul>
        </main>
        {projects && (
          <aside>
            <div className="row"><h2>Projects</h2><a href="/settings">Project settings</a></div>
            <ul>
              {projects.length
                ? projects.map((p) => (
                  <ProjectRow key={p.name} project={p} busy={busy} act={act} open={projects.length === 1} />))
                : <li className="soft">There are no project files yet.</li>}
            </ul>
          </aside>
        )}
      </div>
    </div>
  );
}
