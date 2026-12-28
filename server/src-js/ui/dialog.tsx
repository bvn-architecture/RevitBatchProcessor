// The questions a page asks, in place of the browser's own boxes, whose buttons cannot say what
// they do. `<DialogHost />` draws them; the functions can be called from anywhere.

import { useEffect, useRef, useState, useSyncExternalStore } from "react";

export interface Question {
  title: string;
  /** Lines are kept. */
  body?: string;
  /** What the button which goes ahead says. */
  confirm: string;
  /** Defaults to "Cancel". `null` for something only to be read. */
  cancel?: string | null;
  /** It loses or ends something. */
  danger?: boolean;
  field?: { label: string; type?: "text" | "password" };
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
        {question.body && <p className="path">{question.body}</p>}
        {question.field && (
          <label>
            {question.field.label}
            <input type={question.field.type ?? "text"} value={typed} onChange={(e) => setTyped(e.target.value)} />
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
  const first = useSyncExternalStore(subscribe, () => waiting[0]);
  return first ? <Dialog key={first.key} open={first} /> : null;
}
