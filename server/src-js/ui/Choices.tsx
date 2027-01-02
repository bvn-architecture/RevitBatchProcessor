export interface Choice {
  name: string;
  label: string;
  detail: string;
}

/** Ticked ones keep the order they had; one newly ticked goes last. */
export function Choices({ choices, chosen, set, unknownText }:
  { choices: Choice[]; chosen: string[]; set: (names: string[]) => void; unknownText: string }) {
  // still shown, so that it can be taken off
  const unknown = chosen
    .filter((name) => !choices.some((c) => c.name === name))
    .map((name) => ({ name, label: name, detail: unknownText }));
  return (
    <>
      {[...choices, ...unknown].map((c) => (
        <label key={c.name} className="choice">
          <input type="checkbox" checked={chosen.includes(c.name)}
                 onChange={(e) => set(e.target.checked ? [...chosen, c.name] : chosen.filter((n) => n !== c.name))} />
          {" "}{c.label} <span className="soft">{c.detail}</span>
        </label>
      ))}
    </>
  );
}
