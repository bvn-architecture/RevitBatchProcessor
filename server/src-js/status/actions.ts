import { send } from "../ui/api";
import { tell } from "../ui/dialog";

/** What the status page's buttons do: send, say if it failed, then look again. */
export type Act = (url: string, body?: unknown, method?: string, type?: string) => Promise<boolean>;

/** What to say once the server has taken it, if the page does not show it by itself. */
export const done = (url: string): string => {
  if (url.endsWith("/cancel")) return "Cancelling.";
  if (url.endsWith("/run") && !url.endsWith("/session/run") || url.endsWith("/again")) return "Queued.";
  if (url.endsWith("/session")) return "The session is queued.";
  return "";
};

export const act = (refresh: () => void, say: (text: string) => void): Act =>
  async (url, body, method = "POST", type) => {
  const sent = await send(method, url, body, type);
  if (!sent) return false;
  if (!sent.ok) void tell("That did not work", sent.error);
  else if (done(url)) say(done(url));
  refresh();
  return sent.ok;
};
