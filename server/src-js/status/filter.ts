// Which recent runs are asked for. A day is the viewer's own, so it is sent as times.

export type When = "on" | "after" | "before";

/** How a finished run can have ended, as the server names it. */
export const STATES = [
  "succeeded", "failed", "error", "timed_out", "aborted", "cancelled", "interrupted", "nothing_to_do", "skipped",
];

/** `day` is what a date input holds, `yyyy-mm-dd`; `state` is one of `STATES`. "" for either is no filter. */
export function statusUrl(when: When, day: string, state = ""): string {
  const asked = [state && `state=${state}`, dayRange(when, day)].filter((part) => !!part);
  return "/api/status" + (asked.length ? "?" + asked.join("&") : "");
}

function dayRange(when: When, day: string): string {
  const [year, month, date] = day.split("-").map(Number);
  if (!year || !month || !date) return "";
  // by the calendar rather than by 24 hours, as a day the clocks change is longer or shorter
  const start = new Date(year, month - 1, date).getTime();
  const next = new Date(year, month - 1, date + 1).getTime();
  const range = {
    on: `since=${start}&until=${next}`,
    after: `since=${next}`,
    before: `until=${start}`,
  };
  return range[when];
}
