// What is asked before something is run: which files, and whether models change.

import { send } from "./api";
import { confirmed, tell } from "./dialog";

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
  /** Said first, e.g. that it is already running. */
  warning?: string;
  name?: (task: string) => string;
}

export const CHANGES = "This changes models: files are saved, synchronised or moved.";

/** One item for each step, and a warning if any of them changes models. */
export function question(checks: Check[], name: (task: string) => string = (task) => task):
  { warning?: string; items: { text: string; changes: boolean }[] } {
  const items = checks.map((c) => ({
    text: `${name(c.task)}: ${c.files ?? "files not known"}`, changes: !!c.changes_models,
  }));
  return { ...(items.some((i) => i.changes) ? { warning: CHANGES } : {}), items };
}

/** What would stop it, one line each. */
export const problems = (checks: Check[], name: (task: string) => string = (task) => task): string[] =>
  checks.flatMap((c, i) => c.problems.map((p) => `${i + 1}. ${name(c.task)}: ${p}`));

/**
 * Checks the steps against the project, then asks. True to go ahead. `found` is given what the
 * check said, so that a page can show it beside the steps.
 */
export async function mayRun(plan: Plan, found?: (checks: Check[]) => void): Promise<boolean> {
  const sent = await send("POST", "/api/flow-check", { project: plan.project, steps: plan.steps });
  if (!sent) return false;
  if (!sent.ok) {
    await tell("It cannot be run", sent.error);
    return false;
  }
  const checks = (await sent.response.json()) as Check[];
  found?.(checks);
  const wrong = problems(checks, plan.name);
  if (wrong.length) {
    await tell("It cannot be run yet", wrong.join("\n"));
    return false;
  }
  const asked = question(checks, plan.name);
  return confirmed({
    title: plan.title,
    ...asked,
    ...(plan.warning ? { body: plan.warning } : {}),
    confirm: plan.confirm,
    danger: !!asked.warning,
  });
}
