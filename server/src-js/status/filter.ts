// Which recent runs are asked for. A day is the viewer's own, so it is sent as times.

export type When = "on" | "after" | "before";

/** `day` is what a date input holds, `yyyy-mm-dd`, or "" for no filter. */
export function statusUrl(when: When, day: string): string {
  const [year, month, date] = day.split("-").map(Number);
  if (!year || !month || !date) return "/api/status";
  // by the calendar rather than by 24 hours, as a day the clocks change is longer or shorter
  const start = new Date(year, month - 1, date).getTime();
  const next = new Date(year, month - 1, date + 1).getTime();
  const range = {
    on: `since=${start}&until=${next}`,
    after: `since=${next}`,
    before: `until=${start}`,
  };
  return "/api/status?" + range[when];
}
