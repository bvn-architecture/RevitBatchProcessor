import { type ReactNode, useEffect, useState } from "react";

import { get, hasToken, projectUrl } from "../ui/api";
import { confirmed } from "../ui/dialog";
import type { Act } from "./actions";
import { fileName } from "./format";
import { RequestRow } from "./Runs";
import type { Run } from "./types";

interface Props {
  run: Run; // the queued or running run of the session
  act: Act;
  started: () => void; // a script was sent to the session
  console: ReactNode; // the session's log, if it is open
  showLog: (() => void) | null;
}

/** The scripts of the session's project. Only those who can run scripts may list them. */
function useScripts(project: string): string[] {
  const [scripts, setScripts] = useState<string[]>([]);
  useEffect(() => {
    const read = async () => {
      if (!hasToken()) return;
      const lists = await Promise.all([`${projectUrl(project)}/scripts`, "/api/library/scripts"].map(async (url) => {
        const response = await get(url).catch(() => null);
        return response?.ok ? ((await response.json()) as string[]) : [];
      }));
      setScripts([...new Set(lists.flat())]);
    };
    void read();
    const timer = setInterval(read, 5000);
    return () => clearInterval(timer);
  }, [project]);
  return scripts;
}

export function Session({ run, act, started, console, showLog }: Props) {
  const info = run.session!;
  const [script, setScript] = useState("");
  const [keep, setKeep] = useState(false);
  const [sent, setSent] = useState("");
  const scripts = useScripts(info.project);
  const running = info.requests.find((r) => r.state === "running");

  const runScript = async () => {
    const name = script.trim();
    if (!name) return;
    if (await act("/api/session/run", { script: name, keep_changes: keep })) {
      setKeep(false); // asked for each time, as it changes the model
      setSent("");
      started();
    }
  };
  // Sending does not run: that is a press of its own, with the choice about changes in view.
  const sendFile = async (file: File) => {
    if (scripts.includes(file.name)
        && !await confirmed({ title: `Replace the script "${file.name}"?`, confirm: "Replace", danger: true })) return;
    const url = `${projectUrl(info.project)}/scripts/${encodeURIComponent(file.name)}`;
    if (await act(url, await file.text(), "PUT", "text/plain")) {
      setScript(file.name);
      setSent(`Sent ${file.name}. Press Run to run it.`);
    }
  };

  return (
    <section>
      <h2>Live session</h2>
      <div className="row">
        <strong>{info.project}: {fileName(info.file)}</strong>
        <button className="danger" onClick={async () => {
          const yes = await confirmed({
            title: "End the session?", body: "Revit closes without saving.",
            confirm: "End session", cancel: "Keep it open", danger: true,
          });
          if (yes) void act("/api/session/end");
        }}>End session</button>
      </div>
      <div className="soft">
        {run.state === "queued" ? "Waiting for earlier runs…"
          : !info.ready ? "Starting Revit and opening the model…"
          : running ? `Running ${running.script}…` : "Ready."}
      </div>
      <form className="bar" onSubmit={(e) => { e.preventDefault(); void runScript(); }}>
        <input list="session-scripts" aria-label="Script" placeholder="script, e.g. checks/walls.py" size={40}
               value={script} onChange={(e) => setScript(e.target.value)} />
        <datalist id="session-scripts">{scripts.map((s) => <option key={s} value={s} />)}</datalist>
        <label>
          <input type="checkbox" checked={keep} onChange={(e) => setKeep(e.target.checked)} /> keep its changes
          to the model
        </label>
        <button type="submit" className={keep ? "danger" : "primary"}>{keep ? "Run and keep changes" : "Run"}</button>
      </form>
      <p>
        <label>Send a script from this computer:{" "}
          <input type="file" accept=".py" onChange={(e) => {
            const file = e.target.files?.[0];
            e.target.value = ""; // so the same file can be sent again once edited
            if (file) void sendFile(file);
          }} />
        </label>{" "}
        <span role="status" className="good">{sent}</span>
      </p>
      {!console && showLog && <button onClick={showLog}>Show console of the session</button>}
      {/* under the form, so that what a script printed is beside where it was run from */}
      {console}
      <ul>
        {info.requests.slice(-1).map((r) => <RequestRow key={r.number} request={r} project={info.project} />)}
      </ul>
      {info.requests.length > 1 && (
        <details>
          <summary className="soft">{info.requests.length - 1} earlier</summary>
          <ul>
            {info.requests.slice(0, -1).reverse()
              .map((r) => <RequestRow key={r.number} request={r} project={info.project} />)}
          </ul>
        </details>
      )}
    </section>
  );
}
