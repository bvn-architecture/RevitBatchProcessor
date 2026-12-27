import { memo } from "react";

import { isSection, type Line, type Section } from "./model";

interface Props {
  section: Section;
  version: number; // the section itself is changed in place
  toggle: (section: Section) => void;
}

const LineView = memo(function LineView({ line }: { line: Line }) {
  return (
    <div className={"log-line " + line.level} data-line={line.key}>
      {line.text || " "}
    </div>
  );
});

export const SectionView = memo(function SectionView({ section, toggle }: Props) {
  const { open, errors, broken } = section;
  const lines = () => section.items.map((item) => isSection(item)
    ? <SectionView key={item.key} section={item} version={item.version} toggle={toggle} />
    : <LineView key={item.key} line={item} />);
  if (section.kind === "output") return <div className="log-section output">{lines()}</div>;
  let head = `${open ? "⊟" : "⊞"} ${section.title} · ${section.lines} lines`;
  if (errors) head += ` · ${errors} error${errors > 1 ? "s" : ""}`;
  if (broken) head += ` · ${broken}`;
  return (
    <div className={"log-section " + section.kind}>
      <button type="button" className={"log-head" + (errors || broken ? " bad" : "")}
              aria-expanded={open} onClick={() => toggle(section)}>
        {head}
      </button>
      {open && (
        <div className="log-body">{lines()}</div>
      )}
    </div>
  );
});
