import { useMemo, useState } from "react";

import { PageTitle } from "../ui/PageTitle";
import { act as actor } from "./actions";
import { Console, type Watched } from "./Console";
import { ProjectRow } from "./Projects";
import { CancelButton, Current, RecentRun, type ShowConsole } from "./Runs";
import { Session } from "./Session";
import "./style.css";
import { useStatus } from "./useStatus";

export function StatusPage() {
  const { status, projects, problem, refresh } = useStatus();
  const act = useMemo(() => actor(() => void refresh()), [refresh]);
  // `key` starts the console over when it is asked for again
  const [console_, setConsole] = useState<{ key: number; watched: Watched } | null>(null);

  const show: ShowConsole = (run, file) => setConsole((shown) => ({
    key: (shown?.key ?? 0) + 1,
    watched: { run: run.id, index: run.files.findIndex((f) => f.path === file.path), path: file.path },
  }));

  const waiting = status ? [status.current, ...status.queued].filter((r) => !!r) : [];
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
          <h2>Projects</h2>
          <ul>
            {projects.length
              ? projects.map((p) => <ProjectRow key={p.name} project={p} busy={busy} act={act} />)
              : <li className="soft">There are no project files yet.</li>}
          </ul>
        </section>
      )}
      <h2>Now running</h2>
      <div className="card">{status ? <Current run={status.current} act={act} show={show} /> : "Loading…"}</div>
      {console_ && <Console key={console_.key} watched={console_.watched} close={() => setConsole(null)} />}
      <h2>Queued</h2>
      <ul>
        {status && (status.queued.length
          ? status.queued.map((r) => (
            <li key={r.id} className="row"><span>{r.task}</span><CancelButton run={r} act={act} /></li>))
          : <li className="soft">The queue is empty.</li>)}
      </ul>
      <h2>Recent</h2>
      <ul>
        {status && (status.recent.length
          ? status.recent.map((r) => <RecentRun key={r.id} run={r} act={act} show={show} />)
          : <li className="soft">No runs yet.</li>)}
      </ul>
    </div>
  );
}
