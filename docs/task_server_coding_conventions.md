# Task server: coding conventions

For the code in `server/`. The rest of Revit Batch Processor is not covered. The front end
rules are taken from the RoomMate project.

## Front end

- **React and TypeScript, built by Vite.** Source is in `server/src-js/`. TypeScript is `strict`,
  with `noUncheckedIndexedAccess` and `exactOptionalPropertyTypes`.
- **The server only returns JSON.** It never builds HTML, and assumes nothing about how the
  page looks.

### No duplicated code

- What a second page needs moves to `src-js/ui/`, and the page's own copy is deleted, not left
  beside it. It does not move there before a second page wants it.
- A page (`src-js/status/`, `src-js/flows/`) keeps only what is its own: layout, types, rules
  and endpoints. Rules which can be written without React go in plain `.ts` files.

### CSS

- Loaded in this order: `ui/tokens.css`, `ui/base.css`, then the page's `style.css`.
- Colours are written only in `ui/tokens.css`. Elsewhere use its variables, with no fallback
  hex values.
- A page's rule which repeats one in `ui/` is a bug.
- Both pages are in one stylesheet, so a page's rules are limited to its own elements (for
  example under `.status-page`).

### Tests and build

- A test sits beside what it tests: `model.ts`, `model.test.ts`.
- The build in `server/web/` is committed, so the server builds without Node. After changing
  `src-js/`, in `server/`:

  ```
  npm run typecheck && npm test && npm run build
  ```

  Commit `web/` with the change. CI fails if it is out of date.
- Check a change by using the page in a real browser, not only by reading it or with tests.
  A simulated browser does not apply the content security policy, and does not behave like a
  real one everywhere.
- The content security policy allows only files served by the server: no inline script or
  style tags, and nothing from another site.

## Both Rust and front end

- Comments explain **why**, not what the code already says.
- A module past about 500 lines (not counting tests) is a candidate for splitting. If it stays
  whole, its header says why.
- Line endings are LF in `src-js/` and `web/`, so a build is the same on every machine.
