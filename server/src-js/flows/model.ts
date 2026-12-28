// The rules of the flow builder, apart from how it is drawn.

/** Where a block's scripts run, as the server names it. */
export const RUNS = {
  revit: "in Revit",
  outside: "outside Revit",
  both: "in Revit, then outside it",
};

export const frame = (b: Block | undefined): string => (b?.runs ? ` runs-${b.runs}` : "");

export interface Block {
  name: string;
  title?: string | null;
  description?: string | null;
  error?: string | null;
  uses_files: string;
  provides_files?: string | null;
  runs?: keyof typeof RUNS | null;
  /** Made on the web page, so it can be changed there. */
  made?: boolean;
  changes_models?: boolean;
  worksets: string;
  instances: number;
  instance_stagger_s?: number | null;
  per_file_s: number;
  needs_values: string[];
  needs_output_of?: string[];
  settings: { name: string; label: string; default: string }[];
}

export interface Step {
  task: string;
  instances?: number | null;
  instance_stagger_s?: number | null;
  per_file_s?: number | null;
  worksets?: string | null;
  values?: Record<string, string> | null;
  /** Switched off for running; not saved. */
  off?: boolean;
  /** Tells apart steps of the same task while they are on the page; not saved. */
  key?: number;
}

export interface Flow {
  name: string;
  saved: boolean;
  error?: string | null;
  steps: Step[];
}

import type { Check } from "../ui/runQuestion";

export type { Check };

const SETTINGS = ["instances", "instance_stagger_s", "per_file_s", "worksets", "values"] as const;

/** A step as it is kept by the server. */
export const saved = (step: Step): Step => Object.fromEntries(
  (["task", ...SETTINGS] as const)
    .filter((k) => step[k] !== undefined && step[k] !== null)
    .map((k) => [k, step[k]])) as unknown as Step;

/** Whether the flow on the page differs from the one which was loaded. */
export const changed = (loaded: Flow | null, name: string, steps: Step[]): boolean =>
  !loaded || loaded.name !== name.trim()
  || JSON.stringify(loaded.steps.map(saved)) !== JSON.stringify(steps.map(saved));

/** Whether leaving the page's steps would lose something. */
export const unsaved = (loaded: Flow | null, name: string, steps: Step[]): boolean =>
  (!!loaded || steps.length > 0) && changed(loaded, name, steps);

let keys = 0;

export const onPage = (step: Step): Step => ({ ...step, key: ++keys });

/** A task may be in a flow more than once, e.g. to select files again. */
export const insert = (steps: Step[], task: string, at: number): Step[] =>
  [...steps.slice(0, at), onPage({ task }), ...steps.slice(at)];

/** The nearest step before `index` which runs this task, or -1. */
export const earlier = (steps: Step[], task: string, index: number): number =>
  steps.slice(0, index).map((s) => s.task).lastIndexOf(task);

export function move(steps: Step[], from: number, to: number): Step[] {
  if (to < 0 || to >= steps.length || from < 0 || from >= steps.length) return steps;
  const next = [...steps];
  next.splice(to, 0, ...next.splice(from, 1));
  return next;
}

/** The earlier step which gathers the files this one uses, or -1. */
export function gatherer(blocks: Block[], steps: Step[], b: Block, index: number): number {
  for (let i = index - 1; i >= 0; i--) {
    const step = steps[i]!;
    if (!step.off && blocks.find((x) => x.name === step.task)?.provides_files === b.uses_files) return i;
  }
  return -1;
}

/** In words, as the line's colour alone does not tell everyone. */
export const whereText = (b: Block): string =>
  [b.runs ? RUNS[b.runs] : "", b.changes_models ? "changes models" : ""].filter((t) => !!t).join(" · ");

export const filesText = (b: Block): string =>
  b.provides_files ? `gathers: ${b.provides_files}` : `files: ${b.uses_files}`;

export const matching = (blocks: Block[], wanted: string): Block[] => {
  const text = wanted.trim().toLowerCase();
  return blocks.filter((b) => `${b.name} ${b.title || ""} ${b.description || ""}`.toLowerCase().includes(text));
};
