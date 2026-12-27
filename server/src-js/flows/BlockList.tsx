import { useState } from "react";

import { type Block, filesText, frame, matching, RUNS, type Step } from "./model";

export function BlockList({ blocks, steps, add }: { blocks: Block[]; steps: Step[]; add: (task: string) => void }) {
  const [search, setSearch] = useState("");
  return (
    <section id="blocks-column">
      <h2>Blocks</h2>
      <input placeholder="search" type="search" value={search} onChange={(e) => setSearch(e.target.value)} />
      <div className="legend soft">
        Scripts run
        {Object.entries(RUNS).map(([runs, text]) => <span key={runs} className={"runs-" + runs}>{text}</span>)}
      </div>
      <ul id="blocks">
        {matching(blocks, search).map((b) => {
          const used = steps.some((s) => s.task === b.name);
          return (
            <li key={b.name} className={"card block" + frame(b)} title={b.runs ? "Runs " + RUNS[b.runs] : undefined}
                draggable={!b.error && !used}
                onDragStart={(e) => e.dataTransfer.setData("text/plain", "block:" + b.name)}>
              <div className="row">
                <strong>{b.title || b.name}</strong>
                {!b.error && <button disabled={used} title="Add to the flow" onClick={() => add(b.name)}>+</button>}
              </div>
              {b.description && <div className="soft">{b.description}</div>}
              {b.error ? <div className="bad path">{b.error}</div> : <div className="soft">{filesText(b)}</div>}
            </li>
          );
        })}
      </ul>
    </section>
  );
}
