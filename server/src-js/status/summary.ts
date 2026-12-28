// What the status page says of a run, apart from how it is drawn.

import { cause } from "../ui/cause";
import { elapsed } from "./format";
import type { FileReport, Run } from "./types";

/** States of a run or a file which leave nothing to look into. */
export const FINE = ["succeeded", "nothing_to_do"];

/** Finished files which need a look. */
export const unsuccessfulFiles = (files: FileReport[]): { file: FileReport; index: number }[] =>
  files.map((file, index) => ({ file, index }))
    .filter(({ file }) => ![...FINE, "pending", "running"].includes(file.state));

const count = (n: number, what: string) => `${n} ${what}${n === 1 ? "" : "s"}`;

/** How a finished run went, in a few words, and whether it needs a look. */
export function outcome(run: Run): { text: string; bad: boolean } {
  if (run.session) {
    const failed = run.session.requests.filter((r) => r.state !== "succeeded").length;
    const all = count(run.session.requests.length, "script");
    return { text: failed ? `${failed} of ${all} unsuccessful` : all, bad: !FINE.includes(run.state) };
  }
  const failed = run.files.filter((f) => !FINE.includes(f.state)).length;
  const all = run.files.length ? count(run.files.length, "file") : "";
  const bad = !FINE.includes(run.state);
  // with no file to count, say why
  const why = !run.files.length && bad ? cause(run.message ?? "") : "";
  if (why) return { text: why, bad };
  return { text: failed ? `${failed} of ${all} unsuccessful` : all, bad: !FINE.includes(run.state) };
}

/** From the first file's start to the end; "" if no file was started. */
export function duration(run: Run): string {
  const starts = run.files.map((f) => f.started_ms).filter((ms) => ms > 0);
  return run.finished_ms && starts.length ? elapsed(Math.min(...starts), run.finished_ms) : "";
}

/** Those which need a look first, each with its place in the run, by which its log is asked for. */
export const ordered = (files: FileReport[]): { file: FileReport; index: number }[] =>
  files.map((file, index) => ({ file, index }))
    .sort((a, b) => Number(FINE.includes(a.file.state)) - Number(FINE.includes(b.file.state)));

/** The time for today's, the date as well for older ones. */
export function when(at: number, now = Date.now()): string {
  const then = new Date(at);
  const time = then.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  return then.toDateString() === new Date(now).toDateString()
    ? `today ${time}`
    : `${then.toLocaleDateString([], { day: "numeric", month: "short" })} ${time}`;
}

/** Shows progress on a tab which is not in front. */
/** "samples: family-report" is a run of that task on that project. */
export function parts(run: Run): { project: string; task: string } {
  const at = run.task.indexOf(": ");
  return at < 0 ? { project: "", task: run.task } : { project: run.task.slice(0, at), task: run.task.slice(at + 2) };
}

export function tabTitle(running: Run[]): string {
  const files = running.flatMap((r) => r.files);
  const done = files.filter((f) => !["pending", "running"].includes(f.state)).length;
  const progress = files.length ? `▶ ${done}/${files.length} · ` : running.length ? "▶ " : "";
  return progress + "Revit batch tasks";
}
