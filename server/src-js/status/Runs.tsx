import { type ReactNode, useEffect, useState } from "react";

import { confirmed } from "../ui/dialog";
import type { Act } from "./actions";
import { elapsed, fileName, words } from "./format";
import { duration, ordered, outcome, when } from "./summary";
import type { FileReport, Request, Run } from "./types";

export type ShowConsole = (run: Run, log: FileReport | "list" | "after") => void;

const StateText = ({ state }: { state: string }) => <span className={state}>{words(state)}</span>;
const Bar = ({ value, max }: { value: number; max: number }) => <progress value={value} max={Math.max(max, 1)} />;
const chainText = (chain: { name: string; step: number; of: number }) =>
  `Chain ${chain.name}: step ${chain.step} of ${chain.of}`;

export function CancelButton({ run, act }: { run: Run; act: Act }) {
  return (
    <button className="danger" onClick={async () => {
      const yes = await confirmed({
        title: `Cancel "${run.task}"?`, body: "Files not yet finished are left undone.",
        confirm: "Cancel run", cancel: "Keep it", danger: true,
      });
      if (yes) void act(`/api/runs/${run.id}/cancel`);
    }}>Cancel</button>
  );
}

const ConsoleButton = ({ run, file, show }: { run: Run; file: FileReport; show: ShowConsole }) =>
  file.log_folder ? <button onClick={() => show(run, file)}>Show console</button> : null;

/** Of the scripts which run outside Revit, and so belong to the run rather than to a file. */
const OutsideButtons = ({ run, show }: { run: Run; show: ShowConsole }) => (
  <div>
    {run.list_log && <button onClick={() => show(run, "list")}>Show console: file list</button>}{" "}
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
  const failed = run.files.filter((f) => !["pending", "running", "succeeded"].includes(f.state)).length;
  return (
    <>
      <div className="row"><strong>{run.task}</strong><CancelButton run={run} act={act} /></div>
      {run.chain && <div className="soft">{chainText(run.chain)}</div>}
      <div className="soft">
        {run.files.length
          ? `${done} of ${run.files.length} files finished` + (failed ? `, ${failed} not successful` : "")
          : "Finding files…"}
      </div>
      <Bar value={done} max={run.files.length} />
      {run.message && <div>{run.message}</div>}
      <OutsideButtons run={run} show={show} />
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
    <li>
      <div className="row">
        <span className="path">{request.number}. {request.script}</span>
        <StateText state={request.state} />
      </div>
      {request.message && <pre>{request.message}</pre>}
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
  const failed = run.files.filter((f) => f.state !== "succeeded").length;
  const again = (text: string, failed_only: boolean) => (
    <button onClick={async () => {
      const count = failed_only ? failed : run.files.length;
      const yes = await confirmed({
        title: `${text}: "${run.task}"?`, body: count ? `Files: ${count}` : "", confirm: "Run",
      });
      if (yes) void act(`/api/runs/${run.id}/again`, { failed_only });
    }}>{text}</button>
  );
  return (
    <div>
      {again("Run again", false)}{" "}
      {failed > 0 && again(`Run the ${failed} unsuccessful again`, true)}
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
  return (
    <li className={bad ? "run unsuccessful" : "run"}>
      <details open={open} onToggle={(e) => setOpen(e.currentTarget.open)}>
        <summary>
          <span className="summary">
            <StateText state={run.state} />
            <span className="path">{run.task}</span>
            <span className={bad ? "bad" : "soft"}>{text}</span>
            <span className="soft">{duration(run)}</span>
            <span className="soft">{when(Number(run.id))}</span>
          </span>
        </summary>
        {run.message && <pre>{run.message}</pre>}
        {run.chain && <div className="soft">{chainText(run.chain)}</div>}
        {run.output_folder && <div className="soft path">Output: {run.output_folder}</div>}
        {run.library_commit && <div className="soft">Script library: {run.library_commit}</div>}
        {run.session
          ? <ul>{run.session.requests.map((r) => <RequestRow key={r.number} request={r} project={run.session!.project} />)}</ul>
          : <Again run={run} act={act} />}
        <OutsideButtons run={run} show={show} />
        {(watching === "list" || watching === "after") && console}
        <ul>
          {ordered(run.files).map(({ file, index }) => (
            <li key={index}>
              <div className="row">
                <span className="path">
                  <strong>{fileName(file.path)}</strong> <span className="soft">{file.path}</span>
                </span>
                <span>
                  <StateText state={file.state} />{" "}
                  <ConsoleButton run={run} file={file} show={show} />
                </span>
              </div>
              {file.message && <pre>{file.message}</pre>}
              {file.log_folder && file.state !== "succeeded"
                && <div className="soft path">Logs: {file.log_folder}</div>}
              {watching === `files/${index}` && console}
            </li>
          ))}
        </ul>
      </details>
    </li>
  );
}
