import type { ReactNode } from "react";

interface Props {
  title: string;
  hint: ReactNode;
  open?: boolean;
  /** Something in here needs attention: said on the heading, so that a closed section shows it. */
  warn?: string | undefined;
  children: ReactNode;
}

/**
 * A section of a form. Closed, its content stays in the page, so nothing half typed is lost
 * and a save sends the same whichever sections are open.
 */
export function Section({ title, hint, open = false, warn, children }: Props) {
  return (
    <details className="block" open={open}>
      <summary>
        <h2>{title}</h2>
        {warn && <span className="warn" role="img" aria-label={warn} title={warn}>▲</span>}
      </summary>
      <p className="hint soft">{hint}</p>
      {children}
    </details>
  );
}

export const openAll = (open: boolean): void => {
  document.querySelectorAll<HTMLDetailsElement>("details.block").forEach((d) => {
    d.open = open;
  });
};
