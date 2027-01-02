import { useState } from "react";

import { Changes } from "../ui/Changes";
import { type Block, filesText, frame, matching, RUNS, type Step, whereText } from "./model";

export function BlockList({ blocks, steps, add }: { blocks: Block[]; steps: Step[]; add: (task: string) => void }) {
  const [search, setSearch] = useState("");
  return (
    <section id="blocks-column">
      <h2>Blocks</h2>
      <input placeholder="search" aria-label="Search the blocks" type="search" value={search} onChange={(e) => setSearch(e.target.value)} />
      <div className="legend soft">
        Scripts run
        {Object.entries(RUNS).map(([runs, text]) => <span key={runs} className={"runs-" + runs}>{text}</span>)}
      </div>
      <ul id="blocks">
        {matching(blocks, search).map((b) => {
          const used = steps.filter((s) => s.task === b.name).length;
          return (
            <li key={b.name} className={"line block" + frame(b)} title={b.runs ? "Runs " + RUNS[b.runs] : undefined}
                draggable={!b.error}
                onDragStart={(e) => e.dataTransfer.setData("text/plain", "block:" + b.name)}>
              <details>
                <summary>
                  <strong>{b.title || b.name}</strong>{" "}
                  <span className="soft">
                    {!b.error && `${filesText(b)} · ${whereText(b)}`}
                    {used > 0 && ` · in the flow${used > 1 ? ` ${used} times` : ""}`}
                  </span>
                  {b.changes_models && <> <Changes /></>}
                </summary>
                {b.description && <div className="soft">{b.description}</div>}
                {b.made && <a href={`/blocks?name=${encodeURIComponent(b.name)}`}>Edit</a>}
              </details>
              {b.error
                ? <div className="bad path">{b.error}</div>
                : <button title="Add to the flow" aria-label={`Add ${b.title || b.name}`} onClick={() => add(b.name)}>+</button>}
            </li>
          );
        })}
      </ul>
    </section>
  );
}
