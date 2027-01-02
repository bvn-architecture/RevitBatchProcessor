// What is asked before something is run: which files, and whether models change.

import { read, send } from "./api";
import { confirmed, tell, whileChecking } from "./dialog";

export interface Check {
  task: string;
  changes_models?: boolean;
  files?: string | null;
  preview: string[];
  problems: string[];
}

export interface Plan {
  project: string;
  /** As a flow's steps; only those which are going to run. */
  steps: { task: string }[];
  title: string;
  confirm: string;
  name?: (task: string) => string;
}

export const CHANGES = "This changes models: files are saved, synchronised or moved.";

export interface Item {
  text: string;
  changes: boolean;
  /** The names, where they are known before running, and how many more there are. */
  files: string[];
  more: number;
}

/** One item for each step, and a warning if something is doubled or any step changes models. */
export function question(checks: Check[], name: (task: string) => string = (task) => task, doubled = ""):
  { warning?: string; items: Item[] } {
  const items = checks.map((c) => ({
    text: `${name(c.task)}: ${c.files ?? "files not known"}`, changes: !!c.changes_models,
    files: c.preview,
    // the server says "12 files" when it knows them, and sends only so many names
    more: Math.max(0, (parseInt(c.files ?? "", 10) || 0) - c.preview.length),
  }));
  const warning = [doubled, items.some((i) => i.changes) ? CHANGES : ""].filter((part) => !!part).join("\n");
  return { ...(warning ? { warning } : {}), items };
}

/** What to say if some of it is queued or running already; "" if none is. */
export function doubled(
  runs: { task: string }[], project: string, tasks: string[], name: (task: string) => string = (task) => task,
): string {
  const found = [...new Set(tasks)].filter((task) => runs.some((r) => r.task === `${project}: ${task}`));
  return found.length ? `ALREADY queued or running on this project: ${found.map(name).join(", ")}.` : "";
}

/** Asked at the time, as the page may not know, or not have looked lately. */
export async function waitingRuns(): Promise<{ task: string }[]> {
  const status = await read<{ running: { task: string }[]; queued: { task: string }[] }>("/api/status").catch(() => null);
  return status ? [...status.running, ...status.queued] : [];
}

/** What would stop it, one line each. */
export const problems = (checks: Check[], name: (task: string) => string = (task) => task): string[] =>
  checks.flatMap((c, i) => c.problems.map((p) => `${i + 1}. ${name(c.task)}: ${p}`));

/**
 * Checks the steps against the project, then asks. True to go ahead. `found` is given what the
 * check said, so that a page can show it beside the steps.
 */
export async function mayRun(plan: Plan, found?: (checks: Check[]) => void): Promise<boolean> {
  const tasks = plan.steps.map((s) => s.task);
  const got = await whileChecking(async () => {
    const sent = await send("POST", "/api/flow-check", { project: plan.project, steps: plan.steps });
    if (!sent) return null;
    if (!sent.ok) return { error: sent.error };
    return { checks: (await sent.response.json()) as Check[], waiting: await waitingRuns() };
  });
  if (!got) return false;
  if (!got.checks) {
    await tell("It cannot be run", got.error);
    return false;
  }
  const { checks } = got;
  found?.(checks);
  const wrong = problems(checks, plan.name);
  if (wrong.length) {
    await tell("It cannot be run yet", wrong.join("\n"));
    return false;
  }
  const asked = question(checks, plan.name, doubled(got.waiting, plan.project, tasks, plan.name));
  return confirmed({
    title: plan.title,
    ...asked,
    confirm: plan.confirm,
    danger: !!asked.warning,
  });
}
