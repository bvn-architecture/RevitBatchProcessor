export const words = (state: string): string => state.replaceAll("_", " ");

export const fileName = (path: string): string => path.split(/[\\/]/).pop() ?? path;

export const clock = (at: number): string => new Date(at).toLocaleTimeString();

export function elapsed(since: number, now = Date.now()): string {
  const s = Math.max(0, Math.floor((now - since) / 1000));
  const two = (n: number) => String(n).padStart(2, "0");
  return `${Math.floor(s / 3600)}:${two(Math.floor(s / 60) % 60)}:${two(s % 60)}`;
}
