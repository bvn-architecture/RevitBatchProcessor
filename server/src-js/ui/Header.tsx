import { useEffect, useState } from "react";

import { read } from "./api";

/** "" until it is known, and for a viewer who may not ask. */
function useVersion(): string {
  const [version, setVersion] = useState("");
  useEffect(() => {
    void read<{ rbp_version: string | null }>("/api/about")
      .then((about) => setVersion(about.rbp_version ?? ""))
      .catch(() => {});
  }, []);
  return version;
}

const PAGES = [["/", "Status"], ["/flows", "Flows"], ["/blocks", "Blocks"], ["/settings", "Settings"], ["/help", "Help"]] as const;

/** The heading of every page, with the ways to the others. */
export function Header({ title }: { title: string }) {
  const version = useVersion();
  return (
    <header className="header">
      <div>
        <div className="product soft">Revit Batch Processor{version && ` v${version}`}</div>
        <h1>{title}</h1>
      </div>
      <nav aria-label="Pages">
        {PAGES.map(([href, text]) => (
          <a key={href} href={href} aria-current={location.pathname === href ? "page" : undefined}>{text}</a>
        ))}
      </nav>
    </header>
  );
}
