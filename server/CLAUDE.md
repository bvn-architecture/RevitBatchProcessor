# Task server

Read [`docs/task_server_coding_conventions.md`](../docs/task_server_coding_conventions.md)
before changing code here.

- `web/` is built: change `src-js/`, then `npm run typecheck && npm test && npm run build` and
  commit both.
- `src-js/status/logview/parser.ts` has the same rules as duHast's
  `batch_processor_log_utils.get_log_sections`; change them together.
