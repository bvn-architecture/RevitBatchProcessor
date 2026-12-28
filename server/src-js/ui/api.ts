// The calls both pages make, and the access token they carry. Watching may be open to the local
// network; anything which changes something, or reads code, needs the token.

import { ask } from "./dialog";

const KEY = "token";

export const hasToken = (): boolean => !!localStorage.getItem(KEY);

/** The server prints an address ending in `#token`: keep it, and take it out of the address bar. */
export function takeTokenFromAddress(): void {
  if (location.hash.length <= 1) return;
  localStorage.setItem(KEY, location.hash.slice(1));
  history.replaceState(null, "", location.pathname);
}

const authorization = (): Record<string, string> => {
  const token = localStorage.getItem(KEY);
  return token ? { Authorization: "Bearer " + token } : {};
};

export const get = (url: string, signal?: AbortSignal): Promise<Response> =>
  fetch(url, { headers: authorization(), ...(signal ? { signal } : {}) });

/** What the server holds, or an error which says what to tell the person. */
export async function read<T>(url: string): Promise<T> {
  const response = await get(url);
  if (response.status === 401) {
    throw new Error("Open the address the server printed when it started, to give the access token.");
  }
  if (!response.ok) throw new Error((await response.text()) || "The server answered " + response.status);
  return (await response.json()) as T;
}

/** The answer, or what to tell the person. */
export type Sent = { ok: true; response: Response } | { ok: false; error: string };

/**
 * Send something which needs the token, asking for it the first time. `null` if the person gave
 * none. A string body is sent as it is when `type` says it is not JSON.
 */
export async function send(
  method: string,
  url: string,
  body?: unknown,
  type = "application/json",
): Promise<Sent | null> {
  if (!hasToken()) {
    const token = (await ask({
      title: "Access token",
      body: "Ask whoever runs the server. It is in the file \"token\" in the server's data folder, and in the address the server prints when it starts. This browser keeps it.",
      field: { label: "Token", type: "password" }, confirm: "Use it",
    }))?.trim();
    if (!token) return null;
    localStorage.setItem(KEY, token);
  }
  const init: RequestInit = { method, headers: { ...authorization(), "Content-Type": type } };
  if (body !== undefined) init.body = type === "application/json" ? JSON.stringify(body) : (body as string);
  try {
    const response = await fetch(url, init);
    if (response.ok) return { ok: true, response };
    if (response.status === 401) {
      localStorage.removeItem(KEY);
      return { ok: false, error: "The access token was not accepted." };
    }
    return { ok: false, error: (await response.text()) || "The server answered " + response.status };
  } catch (error) {
    return { ok: false, error: "Cannot reach the server. " + message(error) };
  }
}

export const message = (error: unknown): string => String((error as Error).message ?? error);

export const projectUrl = (project: string): string => `/api/projects/${encodeURIComponent(project)}`;
