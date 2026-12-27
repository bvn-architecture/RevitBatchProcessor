/** The heading, with the way to the other page. */
export function PageTitle({ title, href, link }: { title: string; href: string; link: string }) {
  return (
    <div className="row">
      <h1>{title}</h1>
      <a href={href}>{link}</a>
    </div>
  );
}
