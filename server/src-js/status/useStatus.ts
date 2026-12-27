import { useCallback, useEffect, useRef, useState } from "react";

import { get, hasToken, message } from "../ui/api";
import type { Project, Status } from "./types";

/**
 * The server's state, asked for every second. The project files are read on each request, so
 * they are asked for less often.
 */
export function useStatus(url: string) {
  const [status, setStatus] = useState<Status | null>(null);
  const [projects, setProjects] = useState<Project[] | null>(null); // null: not for this viewer
  const [problem, setProblem] = useState("");
  const projectsDue = useRef(0);
  const wanted = useRef(url); // an answer to an earlier filter may still be on its way
  wanted.current = url;

  const refresh = useCallback(async () => {
    try {
      const response = await get(url);
      if (response.status === 401) {
        throw new Error(hasToken() ? "The access token was not accepted."
          : "No access token. Open the address the server printed when it started.");
      }
      if (!response.ok) throw new Error("The server answered " + response.status);
      const state = (await response.json()) as Status;
      if (wanted.current !== url) return;
      setStatus(state);
      setProblem("");
      if (Date.now() >= projectsDue.current) {
        projectsDue.current = Date.now() + 5000;
        const answer = await get("/api/projects");
        setProjects(answer.ok ? ((await answer.json()) as Project[]) : null);
      }
    } catch (error) {
      setProblem("Cannot reach the server. " + message(error));
    }
  }, [url]);

  useEffect(() => {
    let stopped = false;
    let timer: ReturnType<typeof setTimeout>;
    const poll = async () => {
      await refresh();
      if (!stopped) timer = setTimeout(poll, 1000);
    };
    void poll();
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }, [refresh]);

  return { status, projects, problem, refresh };
}
