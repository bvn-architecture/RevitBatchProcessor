// The parts of the server's answers which the status page reads.

export interface FileReport {
  path: string;
  state: string;
  message?: string | null;
  log_folder?: string | null;
  attempts: number;
  started_ms: number;
  activity?: {
    script?: { number: number; count: number; name: string } | null;
    progress?: { label?: string | null; current: number; total: number } | null;
  } | null;
}

export interface Request {
  number: number;
  script: string;
  state: string;
  message?: string | null;
  output_folder: string;
}

export interface Run {
  id: string;
  task: string;
  state: string;
  message?: string | null;
  files: FileReport[];
  list_log: boolean;
  before_log: boolean;
  after_log: boolean;
  /** Set once the run is over. */
  finished_ms?: number;
  /** What a queued run waits for. */
  waiting?: string;
  chain?: { name: string; step: number; of: number } | null;
  output_folder?: string | null;
  library_commit?: string | null;
  session?: { project: string; file: string; ready: boolean; requests: Request[] } | null;
}

export interface Status {
  running: Run[];
  queued: Run[];
  recent: Run[];
  not_shown: number;
  revit: { in_use: number; limit: number };
}

export interface Task {
  name: string;
  title?: string | null;
  files: string;
  scripts: string[];
  error?: string | null;
}

export interface Chain {
  name: string;
  tasks: string[];
  error?: string | null;
}

export interface Project {
  name: string;
  root?: string | null;
  revit_version?: number | string | null;
  error?: string | null;
  tasks: Task[];
  chains: Chain[];
}

/** A flow saved on the Flows page. */
export interface SavedFlow {
  name: string;
  saved: boolean;
  error?: string | null;
  steps: { task: string }[];
}
