import { Changes } from "../ui/Changes";
import { CommitInput } from "./CommitInput";
import { type Block, type Check, earlier, filesText, frame, gatherer, RUNS, type Step, whereText } from "./model";

interface Props {
  step: Step;
  index: number;
  steps: Step[];
  blocks: Block[];
  check: Check | undefined;
  change: (step: Step) => void; // the step's settings changed
  toggle: (off: boolean) => void;
  move: (to: number) => void;
  remove: () => void;
  drop: (event: React.DragEvent) => void;
}

const WORKSETS = ["open_all", "close_all", "last_viewed"];

function Settings({ step, block, change }: { step: Step; block: Block; change: (step: Step) => void }) {
  const number = (key: "instances" | "instance_stagger_s" | "per_file_s", label: string,
                  placeholder: number | string, least: number) => (
    <label>
      {label}{" "}
      <CommitInput type="number" min={least} placeholder={String(placeholder)} value={String(step[key] ?? "")}
                   commit={(text) => {
                     const { [key]: _, ...rest } = step;
                     change(text === "" ? rest : { ...rest, [key]: Math.max(least, Math.floor(Number(text))) });
                   }} />
    </label>
  );
  return (
    <details className="settings">
      <summary className="soft">Settings</summary>
      {number("instances", "Revit instances", block.instances, 1)}
      {number("instance_stagger_s", "Seconds between them", block.instance_stagger_s ?? "server's", 0)}
      {number("per_file_s", "Seconds allowed per file", block.per_file_s, 1)}
      <label>
        Worksets{" "}
        <select value={step.worksets || ""} onChange={(e) => {
          const { worksets: _, ...rest } = step;
          change(e.target.value ? { ...rest, worksets: e.target.value } : rest);
        }}>
          <option value="">as the block ({block.worksets.replace("_", " ")})</option>
          {WORKSETS.map((w) => <option key={w} value={w}>{w.replace("_", " ")}</option>)}
        </select>
      </label>
    </details>
  );
}

/** A value the task's scripts read, set for this step alone. */
function Value({ step, declared, change }:
  { step: Step; declared: Block["settings"][number]; change: (step: Step) => void }) {
  return (
    <label>
      {declared.label}{" "}
      <CommitInput type="text" placeholder={declared.default} value={step.values?.[declared.name] ?? ""}
                   commit={(text) => {
                     const values = { ...step.values };
                     if (text.trim() === "") delete values[declared.name];
                     else values[declared.name] = text.trim();
                     const { values: _, ...rest } = step;
                     change(Object.keys(values).length ? { ...rest, values } : rest);
                   }} />
    </label>
  );
}

export function StepCard(props: Props) {
  const { step, index, steps, blocks, check, change } = props;
  const block = blocks.find((b) => b.name === step.task);
  const title = (name: string) => blocks.find((b) => b.name === name)?.title || name;
  const wrong = !block || block.error || check?.problems.length;
  const from = block ? gatherer(blocks, steps, block, index) : -1;

  // What a step reads from others, and whether they come before it.
  const reads = (block?.needs_output_of || []).map((other) => {
    const at = earlier(steps, other, index);
    if (at >= 0) return <div key={other} className="soft">reads step {at + 1}: {title(other)}</div>;
    const later = steps.some((s, i) => i > index && s.task === other);
    return (
      <div key={other} className={later ? "bad" : "soft"}>
        {later ? `reads ${title(other)}, which must come before this step`
          : `reads the last successful run of ${title(other)}`}
      </div>
    );
  });

  return (
    <li>
      <div className={"line step" + frame(block) + (wrong ? " wrong" : "") + (step.off ? " off" : "")}
           title={block?.runs ? "Runs " + RUNS[block.runs] : undefined} draggable
           onDragStart={(e) => e.dataTransfer.setData("text/plain", "step:" + index)}
           onDragOver={(e) => e.preventDefault()}
           onDrop={props.drop} tabIndex={0} aria-label={`Step ${index + 1}, ${title(step.task)}. Alt and arrows move it.`}
           onKeyDown={(e) => {
             const by = { ArrowUp: -1, ArrowDown: 1 }[e.key];
             if (!e.altKey || !by) return;
             e.preventDefault();
             props.move(index + by);
           }}>
        <div className="row">
          <strong>{index + 1}. {title(step.task)}</strong>
          <span className="controls">
            <label className="soft">
              <input type="checkbox" checked={!step.off} aria-label={`Run ${title(step.task)} this time`}
                     onChange={(e) => props.toggle(!e.target.checked)} /> run this time
            </label>
            <button title="Move up" aria-label={`Move ${title(step.task)} up`} disabled={index === 0} onClick={() => props.move(index - 1)}>▲</button>
            <button title="Move down" aria-label={`Move ${title(step.task)} down`} disabled={index === steps.length - 1}
                    onClick={() => props.move(index + 1)}>▼</button>
            <button title="Remove" aria-label={`Remove ${title(step.task)}`} onClick={props.remove}>✕</button>
          </span>
        </div>
        {block ? (
          <div className="soft">
            {block.provides_files || from < 0 ? filesText(block)
              : `files: the ${block.uses_files} gathered by step ${from + 1}`}
            {block.needs_values.length ? ` · values: ${block.needs_values.join(", ")}` : ""}
            {` · ${whereText(block)}`}
            {block.changes_models && <> <Changes /></>}
          </div>
        ) : <div className="bad">There is no such block.</div>}
        {!!block?.settings.length && (
          <div className="settings">
            {block.settings.map((s) => <Value key={s.name} step={step} declared={s} change={change} />)}
          </div>
        )}
        {reads}
        {block && !block.error && !block.provides_files && <Settings step={step} block={block} change={change} />}
        {check?.files && (
          <details>
            <summary className="soft">{check.files}</summary>
            {check.preview.slice(0, 20).map((file) => <div key={file} className="soft path">{file}</div>)}
            {check.preview.length > 20 && <div className="soft">and more; Run lists them all</div>}
          </details>
        )}
        {(check?.problems || []).map((problem) => <div key={problem} className="bad path">{problem}</div>)}
      </div>
    </li>
  );
}
