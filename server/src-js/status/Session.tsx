import { useEffect, useState } from "react";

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
}

/** The scripts of the session's project. Only those who can run scripts may list them. */
function useScripts(project: string): string[] {
  const [scripts, setScripts] = useState<string[]>([]);
  useEffect(() => {
    const read = async () => {
      if (!hasToken()) return;
      const response = await get(`${projectUrl(project)}/scripts`).catch(() => null);
      if (response?.ok) setScripts((await response.json()) as string[]);
    };
    void read();
    const timer = setInterval(read, 5000);
    return () => clearInterval(timer);
  }, [project]);
  return scripts;
}

export function Session({ run, act, started }: Props) {
  const info = run.session!;
  const [script, setScript] = useState("");
  const [keep, setKeep] = useState(false);
  const scripts = useScripts(info.project);
  const running = info.requests.find((r) => r.state === "running");

  const runScript = async (name: string) => {
    if (await act("/api/session/run", { script: name, keep_changes: keep })) started();
  };
  const sendFile = async (file: File) => {
    const url = `${projectUrl(info.project)}/scripts/${encodeURIComponent(file.name)}`;
    if (await act(url, await file.text(), "PUT", "text/plain")) {
      setScript(file.name);
      await runScript(file.name);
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
      <p>
        <input list="session-scripts" placeholder="script, e.g. checks/walls.py" size={40}
               value={script} onChange={(e) => setScript(e.target.value)} />
        <datalist id="session-scripts">{scripts.map((s) => <option key={s} value={s} />)}</datalist>{" "}
        <button className="primary" onClick={() => script.trim() && void runScript(script.trim())}>Run</button>{" "}
        <label>
          <input type="checkbox" checked={keep} onChange={(e) => setKeep(e.target.checked)} /> keep its changes
          to the model
        </label>
      </p>
      <p>
        <label>Send a script from this computer and run it:{" "}
          <input type="file" accept=".py" onChange={(e) => {
            const file = e.target.files?.[0];
            e.target.value = ""; // so the same file can be sent again once edited
            if (file) void sendFile(file);
          }} />
        </label>
      </p>
      <ul>{[...info.requests].reverse().map((r) => <RequestRow key={r.number} request={r} project={info.project} />)}</ul>
    </section>
  );
}
