// The questions a page asks, in place of the browser's own boxes, whose buttons cannot say what
// they do. `<DialogHost />` draws them; the functions can be called from anywhere.

import { useEffect, useRef, useState, useSyncExternalStore } from "react";

import { Changes } from "./Changes";

export interface Question {
  title: string;
  /** Lines are kept. */
  body?: string;
  /** Said apart and marked, e.g. that models change. */
  warning?: string;
  /** A numbered list; `changes` marks those which change models. */
  items?: { text: string; changes: boolean; files?: string[]; more?: number }[];
  /** What the button which goes ahead says. */
  confirm: string;
  /** Defaults to "Cancel". `null` for something only to be read. */
  cancel?: string | null;
  /** It loses or ends something. */
  danger?: boolean;
  /** `options` are offered, and anything else can be typed. */
  field?: { label: string; type?: "text" | "password"; options?: string[] };
}

interface Open {
  key: number;
  question: Question;
  answer: (value: string | null) => void;
}

let waiting: Open[] = []; // the first is shown
let keys = 0;
let changed = () => {};

const subscribe = (listener: () => void) => {
  changed = listener;
  return () => {
    changed = () => {};
  };
};

const CHECKING = { key: 0 } as const;
let checking = false;

/**
 * Runs what has to be found out before a question, with the page held and saying so. `null`,
 * doing nothing, if that is going on already: a second click must not start a second question.
 */
export async function whileChecking<T>(work: () => Promise<T>): Promise<T | null> {
  if (checking) return null;
  checking = true;
  changed();
  try {
    return await work();
  } finally {
    checking = false;
    changed();
  }
}

function Checking() {
  const box = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    if (!box.current?.open) box.current?.showModal();
  }, []);
  return <dialog ref={box} className="checking" onCancel={(e) => e.preventDefault()}>Checking…</dialog>;
}

/** What was typed ("" without a field), or `null` if the person said no. */
export const ask = (question: Question): Promise<string | null> =>
  new Promise((answer) => {
    waiting = [...waiting, { key: ++keys, question, answer }];
    changed();
  });

export const confirmed = async (question: Question): Promise<boolean> => (await ask(question)) !== null;

export const tell = async (title: string, body?: string): Promise<void> => {
  await ask({ title, ...(body ? { body } : {}), confirm: "OK", cancel: null });
};

export const mayLoseChanges = (): Promise<boolean> =>
  confirmed({
    title: "Leave without saving?", body: "The changes on this page are lost.",
    confirm: "Leave", cancel: "Stay", danger: true,
  });

function Dialog({ open }: { open: Open }) {
  const { question } = open;
  const [typed, setTyped] = useState("");
  const box = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    // the first thing in it gets the focus: the field, or else the button which does nothing
    if (!box.current?.open) box.current?.showModal();
  }, []);
  const settle = (value: string | null) => {
    waiting = waiting.filter((w) => w !== open);
    changed();
    open.answer(value);
  };
  return (
    <dialog ref={box} aria-labelledby="dialog-title" onCancel={(e) => { e.preventDefault(); settle(null); }}>
      <form onSubmit={(e) => { e.preventDefault(); settle(typed); }}>
        <h2 id="dialog-title">{question.title}</h2>
        {question.warning && <p className="warning bad">{question.warning}</p>}
        {question.body && <p className="path">{question.body}</p>}
        {question.items && (
          <ol className={question.items.length === 1 ? "one" : ""}>
            {question.items.map((item, i) => (
              <li key={i} className="path">
                {item.text} {item.changes && <Changes />}
                {!!item.files?.length && (
                  // open where it matters and is short enough to read at a glance
                  <details open={item.changes && item.files.length <= 10}>
                    <summary className="soft">Show the files</summary>
                    <ul>
                      {item.files.map((file) => <li key={file}>{file}</li>)}
                      {!!item.more && <li className="soft">and {item.more} more</li>}
                    </ul>
                  </details>
                )}
              </li>
            ))}
          </ol>
        )}
        {question.field && (
          <label>
            {question.field.label}
            <input type={question.field.type ?? "text"} list={question.field.options ? "dialog-options" : undefined}
                   value={typed} onChange={(e) => setTyped(e.target.value)} />
            <datalist id="dialog-options">
              {question.field.options?.map((o) => <option key={o} value={o} />)}
            </datalist>
          </label>
        )}
        <div className="answers">
          {question.cancel !== null && (
            <button type="button" onClick={() => settle(null)}>{question.cancel ?? "Cancel"}</button>
          )}
          <button type="submit" className={question.danger ? "danger" : "primary"}>{question.confirm}</button>
        </div>
      </form>
    </dialog>
  );
}

export function DialogHost() {
  const first = useSyncExternalStore(subscribe, () => waiting[0] ?? (checking ? CHECKING : undefined));
  if (!first) return null;
  return "question" in first ? <Dialog key={first.key} open={first} /> : <Checking />;
}
