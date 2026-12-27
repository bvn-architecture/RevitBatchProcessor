import { useEffect, useLayoutEffect, useRef, useState } from "react";

import { get, message } from "../ui/api";
import { SectionView } from "./logview/LogSections";
import { LogModel, type Section } from "./logview/model";

/** One log of one run: a file's, or that of the scripts run outside Revit. */
export interface Watched {
  run: string;
  /** Its part of the address: `files/0`, `list` or `after`. */
  log: string;
  title: string;
}

interface Chunk {
  text: string;
  next: number;
  done: boolean;
}

/** Follows the log until it is complete. Give it a new `key` to start over. */
export function Console({ watched, close }: { watched: Watched; close: () => void }) {
  const [model] = useState(() => new LogModel(undefined, !watched.log.startsWith("files/")));
  const [, setDrawn] = useState(0);
  const [note, setNote] = useState("");
  const [target, setTarget] = useState<{ line: number } | null>(null);
  const section = useRef<HTMLElement>(null);
  const box = useRef<HTMLDivElement>(null);
  const follow = useRef(true);
  const redraw = () => setDrawn((n) => n + 1);

  // braces: newer browsers return a promise here, which React would call as the clean up
  useEffect(() => {
    void section.current?.scrollIntoView({ block: "nearest" });
  }, []);

  useEffect(() => {
    let stopped = false;
    let timer: ReturnType<typeof setTimeout>;
    let next = 0;
    // this effect runs twice in development, and the model must not be fed twice at once
    const read = async (): Promise<void> => {
      try {
        for (;;) {
          const url = `/api/runs/${watched.run}/${watched.log}/console?from=${next}`;
          const response = await get(url);
          if (stopped) return;
          if (!response.ok) {
            setNote(`Could not read the console: the server answered ${response.status}.`);
            break;
          }
          const chunk = (await response.json()) as Chunk;
          if (stopped) return;
          const more = chunk.next > next;
          next = chunk.next;
          // Keep following the end, unless the reader has scrolled up.
          const at = box.current;
          follow.current = !!at && at.scrollHeight - at.scrollTop - at.clientHeight < 40;
          model.feed(chunk.text);
          if (chunk.done) model.finish();
          setNote(chunk.done && !next
            ? `The console log is empty (${watched.log} of run ${watched.run}).` : "");
          redraw();
          if (chunk.done) return;
          if (!more) break;
        }
      } catch (error) {
        setNote("Could not read the console: " + message(error));
      }
      if (!stopped) timer = setTimeout(read, 1000);
    };
    void read();
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }, [model, watched]);

  useLayoutEffect(() => {
    if (follow.current && box.current) box.current.scrollTop = box.current.scrollHeight;
    follow.current = false;
  });

  useLayoutEffect(() => {
    if (target) box.current?.querySelector(`[data-line="${target.line}"]`)?.scrollIntoView({ block: "center" });
  }, [target]);

  const change = (what: () => void) => () => {
    what();
    redraw();
  };
  const toggle = useRef((s: Section) => {
    model.toggle(s);
    redraw();
  }).current;

  return (
    <section id="console" ref={section}>
      <div className="row">
        <h2>Console: {watched.title}</h2>
        <span>
          <button onClick={() => {
            const line = model.nextError();
            if (line !== null) setTarget({ line });
          }}>Next error</button>{" "}
          {watched.log.startsWith("files/") && (
            <>
              <button onClick={change(() => model.all(true))}>Expand all</button>{" "}
              <button onClick={change(() => model.all(false))}>Collapse all</button>{" "}
            </>
          )}
          <button onClick={close}>Hide console</button>
        </span>
      </div>
      <div className="soft">{note}</div>
      <div id="console-text" className="card" tabIndex={0} ref={box}>
        {model.sections.map((s) => <SectionView key={s.key} section={s} version={s.version} toggle={toggle} />)}
      </div>
    </section>
  );
}
