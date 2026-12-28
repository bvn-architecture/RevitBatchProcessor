import { createContext, useContext, useEffect, useState } from "react";

import { read } from "../ui/api";
import { parts } from "./summary";
import type { Run } from "./types";

/** What the status page knows of the blocks, by name. */
export type Blocks = Map<string, { name: string; title?: string | null; changes_models?: boolean }>;

export const BlocksContext = createContext<Blocks>(new Map());

export function useLoadedBlocks(): Blocks {
  const [blocks, setBlocks] = useState<Blocks>(new Map());
  useEffect(() => {
    void read<{ name: string; title?: string | null; changes_models?: boolean }[]>("/api/blocks")
      .then((all) => setBlocks(new Map(all.map((b) => [b.name, b]))))
      .catch(() => {});
  }, []);
  return blocks;
}

/** By their titles, where they have them. */
export function useNames() {
  const blocks = useContext(BlocksContext);
  const title = (name: string) => blocks.get(name)?.title || name;
  const changes = (names: string[]) => names.some((name) => !!blocks.get(name)?.changes_models);
  const run = (of: Run) => {
    const { project, task } = parts(of);
    return project ? `${project}: ${title(task)}` : task;
  };
  return { title, changes, run };
}
