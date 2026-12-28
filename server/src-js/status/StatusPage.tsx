import { useEffect, useMemo, useState } from "react";

import { hasToken, read } from "../ui/api";
import { Header } from "../ui/Header";
import { act as actor } from "./actions";
import { Console, type Watched } from "./Console";
import { STATES, statusUrl, type When } from "./filter";
import { clock, fileName, words } from "./format";
import { ProjectRow } from "./Projects";
import { CancelButton, Current, RecentRun, type ShowConsole } from "./Runs";
import { outcome, parts, tabTitle } from "./summary";
import { BlocksContext, useLoadedBlocks } from "./titles";
import type { SavedFlow } from "./types";
import { Session } from "./Session";
import "./style.css";
import { useStatus } from "./useStatus";

export function StatusPage() {
  const [day, setDay] = useState("");
  const [from, setFrom] = useState<When>("on");
  const [state, setState] = useState("");
  const [onlyBad, setOnlyBad] = useState(false);
  const [only, setOnly] = useState(""); // a project
  const blocks = useLoadedBlocks();
  const [flows, setFlows] = useState<SavedFlow[]>([]);
  useEffect(() => {
    void read<SavedFlow[]>("/api/flows").then((all) => setFlows(all.filter((f) => f.saved))).catch(() => {});
  }, []);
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
      ? { run: run.id, log, title: `${run.task}, ${log === "list" ? "file list" : `${log} scripts`}` }
      : { run: run.id, log: `files/${run.files.findIndex((f) => f.path === log.path)}`, title: fileName(log.path) },
  }));
  /** The open log, for the run it belongs to; it is drawn beside what was clicked. */
  const consoleOf = (run: string) => console_?.watched.run === run
    && <Console key={console_.key} watched={console_.watched} close={() => setConsole(null)} />;

  const waiting = status ? [...status.running, ...status.queued] : [];
  const session = waiting.find((r) => r.session);
  const sessionScriptSent = () => {
    const file = session?.files.find((f) => f.log_folder);
    if (session && file && console_?.watched.run !== session.id) show(session, file);
  };

  const projectNames = [...new Set((status?.recent ?? []).map((r) => parts(r).project).filter((p) => !!p))].sort();
  const listed = (status?.recent ?? []).filter((r) => !only || parts(r).project === only);
  const unsuccessful = listed.filter((r) => outcome(r).bad);
  const recent = onlyBad ? unsuccessful : listed;
  // the session has its own section, with its log
  const batches = status?.running.filter((r) => !r.session) ?? [];
  // e.g. filtered away while its log is open
  const elsewhere = console_ && status
    && ![...waiting, ...recent].some((r) => r.id === console_.watched.run);

  return (
    <BlocksContext.Provider value={blocks}>
    <div className="page status-page">
      <Header title="Status" />
      {problem && (
        <p className="banner bad" role="alert">
          {problem}{seen > 0 && ` Showing how things were at ${clock(seen)}.`}
        </p>
      )}
      <p className="notice" role="status">{notice.text}</p>
      {session && (
        <Session run={session} act={act} started={sessionScriptSent} console={consoleOf(session.id)}
                 showLog={session.files.some((f) => f.log_folder)
                   ? () => show(session, session.files.find((f) => f.log_folder)!) : null} />
      )}
      <div className="columns">
        <main className={problem && seen ? "stale" : ""}>
          <div className="row">
            <h2>Now running</h2>
            {status && (
              <span className="soft">
                Revit: {status.revit.in_use} of {status.revit.limit} in use
                <a className="jump" href="#projects"> · Projects ↓</a>
              </span>
            )}
          </div>
          {batches.map((run) => (
            <div key={run.id} className="card">
              <Current run={run} act={act} show={show} console={consoleOf(run.id)} />
            </div>
          ))}
          {!batches.length && (
            <div className="card soft">
              {!status ? (problem ? "Nothing to show." : "Loading…")
                : status.running.length ? "Only the live session, above."
                : <>Nothing is running. Open a project to run a block or a flow. <a href="/help">How it works</a></>}
            </div>
          )}
          {!!status?.queued.length && (
            <>
              <h2>Queued</h2>
              <ul>
                {status.queued.map((r) => (
                  <li key={r.id} className="row line">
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
              Project{" "}
              <select value={only} onChange={(e) => setOnly(e.target.value)}>
                <option value="">any</option>
                {projectNames.map((p) => <option key={p} value={p}>{p}</option>)}
              </select>
            </label>
            <label>
              Date{" "}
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
                Only unsuccessful ({unsuccessful.length} of {listed.length} listed)
              </label>
            )}
            {(day || state || onlyBad || only) && (
              <button onClick={() => { setDay(""); setState(""); setOnlyBad(false); setOnly(""); }}>Clear filters</button>
            )}
          </div>
          {elsewhere && console_ && consoleOf(console_.watched.run)}
          <ul>
            {!!recent.length && (
              // each row says what it is without these, so they are not read out
              <li className="line soft columns-named" aria-hidden="true">
                <span className="summary">
                  <span>Status</span><span>Run</span><span>Result</span><span>Took</span><span>When</span>
                </span>
              </li>
            )}
            {recent.map((r) => {
              const watching = console_?.watched.run === r.id ? console_.watched.log : null;
              return (
                <RecentRun key={r.id} run={r} act={act} show={show} watching={watching} console={consoleOf(r.id)} />
              );
            })}
            {status && !recent.length
              && <li className="soft line">{day || state || onlyBad || only ? "No finished runs match." : "No runs yet."}</li>}
            {status && status.not_shown > 0 && <li className="soft line">{status.not_shown} older runs are not shown. Choose a date to see them.</li>}
          </ul>
        </main>
        {!projects && !hasToken() && status && (
          <aside id="projects">
            <h2>Projects</h2>
            <p className="soft">
              To run things, open the address the server printed when it started: it carries the access token.
            </p>
          </aside>
        )}
        {projects && (
          <aside id="projects">
            <h2>Projects</h2>
            <ul>
              {projects.length
                ? projects.map((p) => (
                  <ProjectRow key={p.name} project={p} act={act} open={projects.length === 1}
                              flows={flows} inSession={!!session} />))
                : <li className="soft line">There are no project files yet.</li>}
            </ul>
          </aside>
        )}
      </div>
    </div>
    </BlocksContext.Provider>
  );
}
