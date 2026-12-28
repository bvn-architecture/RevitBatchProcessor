// A block's task file and the form which edits it, apart from how they are drawn.

export interface Setting {
  name: string;
  label: string;
  default: string;
}

/** As the server holds it. What the form does not show is sent back as it came. */
export interface TaskFile {
  title?: string | null;
  description?: string | null;
  uses_files?: string;
  provides_files?: string | null;
  settings?: Setting[];
  needs_values?: string[];
  needs_output_of?: string[];
  changes_models?: boolean;
  scripts: string[];
  before?: string[];
  after?: string[];
  after_always?: boolean;
  open?: { worksets?: string; [other: string]: unknown };
  timeouts?: { per_file_s?: number; [other: string]: unknown };
  on_failure?: unknown;
  instances?: number;
  instance_stagger_s?: number | null;
}

export interface Source {
  project: string;
  script: string;
  before?: string | null;
  after?: string | null;
}

export interface Form {
  title: string;
  description: string;
  gathers: boolean;
  fileSet: string;
  settings: Setting[];
  /** Separated by commas. */
  needsValues: string;
  needsOutputOf: string[];
  changesModels: boolean;
  worksets: string;
  instances: string;
  perFile: string;
  stagger: string;
  project: string;
  script: string;
  before: string;
  after: string;
  afterAlways: boolean;
  /** Copy the scripts again when saving. */
  copy: boolean;
}

export const WORKSETS = ["close_all", "open_all", "last_viewed"];

export const toForm = (task: TaskFile, source: Source | null): Form => ({
  title: task.title ?? "",
  description: task.description ?? "",
  gathers: !!task.provides_files,
  fileSet: task.provides_files || task.uses_files || "",
  settings: (task.settings ?? []).map((s) => ({ ...s })),
  needsValues: (task.needs_values ?? []).join(", "),
  needsOutputOf: [...(task.needs_output_of ?? [])],
  changesModels: !!task.changes_models,
  worksets: task.open?.worksets ?? "close_all",
  instances: String(task.instances ?? 1),
  perFile: String(task.timeouts?.per_file_s ?? 1800),
  stagger: task.instance_stagger_s == null ? "" : String(task.instance_stagger_s),
  project: source?.project ?? "",
  script: source?.script ?? "",
  before: source?.before ?? "",
  after: source?.after ?? "",
  afterAlways: !!task.after_always,
  copy: false,
});

export function toTask(form: Form, kept: TaskFile): TaskFile {
  const set = form.fileSet.trim();
  return {
    ...kept,
    title: form.title.trim() || null,
    description: form.description.trim() || null,
    uses_files: form.gathers ? "" : set,
    provides_files: form.gathers ? set : null,
    settings: form.settings.map((s) => ({ ...s, name: s.name.trim(), label: s.label.trim() || s.name.trim() })),
    needs_values: form.needsValues.split(",").map((v) => v.trim()).filter((v) => !!v),
    needs_output_of: form.needsOutputOf,
    changes_models: form.changesModels,
    after_always: form.afterAlways && !form.gathers,
    open: { ...kept.open, worksets: form.worksets },
    timeouts: { ...kept.timeouts, per_file_s: Number(form.perFile) },
    instances: Number(form.instances),
    instance_stagger_s: form.stagger.trim() ? Number(form.stagger) : null,
  };
}

export const sourceOf = (form: Form): Source => ({
  project: form.project,
  script: form.script,
  ...(form.before && !form.gathers ? { before: form.before } : {}),
  ...(form.after && !form.gathers ? { after: form.after } : {}),
});

/** Why the form cannot be saved, or null. The server checks what it means. */
export function mistake(form: Form, isNew: boolean): string | null {
  if (!form.fileSet.trim()) return "Name the file set.";
  if ((isNew || form.copy) && !(form.project && form.script)) return "Choose the project and its script.";
  if (!(Number(form.instances) >= 1)) return "There must be at least one instance.";
  if (!(Number(form.perFile) >= 1)) return "Give the seconds allowed per file.";
  if (form.settings.some((s) => !s.name.trim())) return "Every setting needs a name.";
  return null;
}
