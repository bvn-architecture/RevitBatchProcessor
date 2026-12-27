import { send } from "../ui/api";

/** What the status page's buttons do: send, say if it failed, then look again. */
export type Act = (url: string, body?: unknown, method?: string, type?: string) => Promise<boolean>;

export const act = (refresh: () => void): Act => async (url, body, method = "POST", type) => {
  const sent = await send(method, url, body, type);
  if (!sent) return false;
  if (!sent.ok) alert(sent.error);
  refresh();
  return sent.ok;
};
