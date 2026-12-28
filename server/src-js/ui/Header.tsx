const PAGES = [["/", "Status"], ["/flows", "Flows"], ["/blocks", "Blocks"], ["/settings", "Settings"]] as const;

/** The heading of every page, with the ways to the others. */
export function Header({ title }: { title: string }) {
  return (
    <header className="header">
      <h1>{title}</h1>
      <nav aria-label="Pages">
        {PAGES.map(([href, text]) => (
          <a key={href} href={href} aria-current={location.pathname === href ? "page" : undefined}>{text}</a>
        ))}
      </nav>
    </header>
  );
}
