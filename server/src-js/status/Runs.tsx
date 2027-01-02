import { type ReactNode, useEffect, useState } from "react";

import { confirmed, whileChecking } from "../ui/dialog";
import type { Act } from "./actions";
import { elapsed, fileName, words } from "./format";
import { read } from "../ui/api";
import { cause, shortPaths } from "../ui/cause";
import { CHANGES, doubled, waitingRuns } from "../ui/runQuestion";
import { useNames } from "./titles";
import { duration, ordered, outcome, parts, unsuccessfulFiles, when } from "./summary";
import type { FileReport, Request, Run } from "./types";

export type ShowConsole = (run: Run, log: FileReport | "before" | "list" | "after") => void;

const StateText = ({ state }: { state: string }) => <span className={state}>{words(state)}</span>;
const Bar = ({ value, max }: { value: number; max: number }) => <progress value={value} max={Math.max(max, 1)} />;
const chainText = (chain: { name: string; step: number; of: number }) =>
  `Flow ${chain.name}: step ${chain.step} of ${chain.of}`;

/** What went wrong in a line, with the whole message behind it. */
function Message({ text }: { text: string }) {
  const short = cause(text);
  if (short === text.trim()) return <div className="bad path">{short}</div>;
  return (
    <details className="message">
      <summary><span className="bad path">{short}</span> <span className="soft">· whole message</span></summary>
      <pre>{shortPaths(text)}</pre>
    </details>
  );
}

export function CancelButton({ run, act }: { run: Run; act: Act }) {
  const names = useNames();
  return (
    <button className="danger" onClick={async () => {
      const yes = await confirmed({
        title: `Cancel "${names.run(run)}"?`, body: "Files not yet finished are left undone.",
        confirm: "Cancel run", cancel: "Keep it", danger: true,
      });
      if (yes) void act(`/api/runs/${run.id}/cancel`);
    }}>Cancel</button>
  );
}

const ConsoleButton = ({ run, file, show }: { run: Run; file: FileReport; show: ShowConsole }) =>
  file.log_folder ? (
    <button aria-label={`Show console of ${fileName(file.path)}`} onClick={() => show(run, file)}>Show console</button>
  ) : null;

/** Of the scripts which run outside Revit, and so belong to the run rather than to a file. */
const OutsideButtons = ({ run, show }: { run: Run; show: ShowConsole }) => (
  <div>
    {run.list_log && <button onClick={() => show(run, "list")}>Show console: file list</button>}{" "}
    {run.before_log && <button onClick={() => show(run, "before")}>Show console: before scripts</button>}{" "}
      {run.after_log && <button onClick={() => show(run, "after")}>Show console: after scripts</button>}
  </div>
);

function RunningFile({ run, file, show }: { run: Run; file: FileReport; show: ShowConsole }) {
  const script = file.activity?.script;
  const progress = file.activity?.progress;
  return (
    <div>
      <p className="path"><strong>{fileName(file.path)}</strong><span className="soft block">{file.path}</span></p>
      <div className="row">
        <span>{script ? `Script ${script.number} of ${script.count}: ${script.name}`
          : "Starting Revit and opening the model…"}</span>
        <span className="soft">{file.attempts > 1 ? `attempt ${file.attempts}, ` : ""}{elapsed(file.started_ms)}</span>
      </div>
      {progress && (
        <>
          <div className="row">
            <span>{progress.label || "Progress"}</span>
            <span className="soft">{progress.current} of {progress.total}</span>
          </div>
          <Bar value={progress.current} max={progress.total} />
        </>
      )}
      <ConsoleButton run={run} file={file} show={show} />
    </div>
  );
}

/** `console` is the log of this run which is open, if one is. */
export function Current({ run, act, show, console }:
  { run: Run; act: Act; show: ShowConsole; console: ReactNode }) {
  const done = run.files.filter((f) => !["pending", "running"].includes(f.state)).length;
  const failed = unsuccessfulFiles(run.files);
  const names = useNames();
  return (
    <>
      <div className="row"><strong>{names.run(run)}</strong><CancelButton run={run} act={act} /></div>
      {run.chain && <div className="soft">{chainText(run.chain)}</div>}
      <div className="soft">
        {run.files.length
          ? `${done} of ${run.files.length} files finished` + (failed.length ? `, ${failed.length} not successful` : "")
          : "Finding files…"}
      </div>
      <Bar value={done} max={run.files.length} />
      {run.message && <Message text={run.message} />}
      <OutsideButtons run={run} show={show} />
      {!!failed.length && (
        <ul className="failed-files">
          {failed.map(({ file, index }) => (
            <li key={index} className="line">
              <div className="file">
                <span className="path"><strong>{fileName(file.path)}</strong></span>
                <span><StateText state={file.state} /> <ConsoleButton run={run} file={file} show={show} /></span>
              </div>
              {file.message && <Message text={file.message} />}
            </li>
          ))}
        </ul>
      )}
      {/* several, if several instances of Revit are at work */}
      {run.files.map((file, i) => file.state === "running"
        && <RunningFile key={i} run={run} file={file} show={show} />)}
      {/* here and not under its file, which leaves this list when it finishes */}
      {console}
    </>
  );
}

export function RequestRow({ request, project }: { request: Request; project: string }) {
  return (
    <li className={request.state === "failed" ? "line run unsuccessful" : "line"}>
      <div className="row">
        <span className="path">{request.number}. {request.script}</span>
        <StateText state={request.state} />
      </div>
      {request.message && <Message text={request.message} />}
      <div className="soft path">Output: {request.output_folder}</div>
      {request.state === "succeeded" && (
        <a href={`/blocks?project=${encodeURIComponent(project)}&script=${encodeURIComponent(request.script)}`}>
          Make a block from it
        </a>
      )}
    </li>
  );
}

function Again({ run, act }: { run: Run; act: Act }) {
  // as the server chooses them: everything which did not succeed
  const unsuccessful = run.files.filter((f) => f.state !== "succeeded");
  const failed = unsuccessful.length;
  const names = useNames();
  const ask = async (text: string, failed_only: boolean) => {
    const { task } = parts(run);
    const got = await whileChecking(async () => ({
      blocks: await read<{ name: string; changes_models?: boolean }[]>("/api/blocks").catch(() => null),
      waiting: await waitingRuns(),
    }));
    if (!got) return;
    const { blocks } = got;
    // if that cannot be told, ask as though it does
    const changes = !blocks || !!blocks.find((b) => b.name === task)?.changes_models;
    const files = (failed_only ? unsuccessful : run.files).map((f) => f.path);
    const count = `${files.length} file${files.length === 1 ? "" : "s"}`;
    const lines = [
      !files.length ? "The files are chosen when it runs."
        // all of a run is chosen as before, which may by now give others
        : failed_only ? "" : "The files are chosen again as before. Below are those of last time.",
      run.chain ? "Only this step of the flow is run." : "",
    ];
    const warning = [
      doubled(got.waiting, parts(run).project, [task], names.title),
      !blocks ? "Could not check whether this changes models."
        : changes ? `${CHANGES} Running it again can apply a change twice.` : "",
    ].filter((l) => !!l).join("\n");
    const question = {
      title: `${text}: "${names.run(run)}"?`, body: lines.filter((l) => !!l).join("\n"),
      ...(files.length ? { items: [{ text: count, changes, files }] } : {}),
      ...(warning ? { warning } : {}),
    };
    if (await confirmed({ ...question, confirm: "Run", danger: changes })) {
      void act(`/api/runs/${run.id}/again`, { failed_only });
    }
  };
  return (
    <div>
      <button onClick={() => void ask("Run again", false)}>Run again</button>{" "}
      {failed > 0 && (
        <button onClick={() => void ask(`Run the ${failed} unsuccessful again`, true)}>
          Run the {failed} unsuccessful again
        </button>
      )}
    </div>
  );
}

interface RecentProps {
  run: Run;
  act: Act;
  show: ShowConsole;
  /** The log which is open, if it is of this run: `files/0`, `list` or `after`. */
  watching: string | null;
  console: ReactNode;
}

export function RecentRun({ run, act, show, watching, console }: RecentProps) {
  const [open, setOpen] = useState(false);
  // a run which finishes while its log is read stays open
  useEffect(() => {
    if (watching) setOpen(true);
  }, [watching]);
  const { text, bad } = outcome(run);
  const names = useNames();
  return (
    <li className={bad ? "line run unsuccessful" : "line run"}>
      <details open={open} onToggle={(e) => setOpen(e.currentTarget.open)}>
        <summary>
          <span className="summary">
            <span className="state"><StateText state={run.state} /></span>
            <span className="path task">{names.run(run)}</span>
            <span className={"outcome " + (bad ? "bad" : "soft")}>{text}</span>
            <span className="soft took">{duration(run)}</span>
            <span className="soft at">{when(Number(run.id))}</span>
          </span>
        </summary>
        <div className="detail">
        {run.message && <Message text={run.message} />}
        {run.chain && <div className="soft">{chainText(run.chain)}</div>}
        {run.output_folder && <div className="soft path">Output: {run.output_folder}</div>}
        {run.library_commit && <div className="soft">Script library: {run.library_commit}</div>}
        {run.session
          ? <ul>{run.session.requests.map((r) => <RequestRow key={r.number} request={r} project={run.session!.project} />)}</ul>
          : <Again run={run} act={act} />}
        <OutsideButtons run={run} show={show} />
        {(watching === "before" || watching === "list" || watching === "after") && console}
        <ul>
          {ordered(run.files).map(({ file, index }) => (
            <li key={index} className="line">
              <div className="file">
                <span className="path">
                  <strong>{fileName(file.path)}</strong>
                  <span className="soft block">{file.path}</span>
                </span>
                <span>
                  <StateText state={file.state} />{" "}
                  <ConsoleButton run={run} file={file} show={show} />
                </span>
              </div>
              {file.message && <Message text={file.message} />}
              {file.log_folder && file.state !== "succeeded"
                && <div className="soft path">Logs: {file.log_folder}</div>}
              {watching === `files/${index}` && console}
            </li>
          ))}
        </ul>
        </div>
      </details>
    </li>
  );
}
