import { useEffect, type Dispatch, type SetStateAction } from "react";
import { listen } from "@tauri-apps/api/event";
import { isTauri } from "@tauri-apps/api/core";
import type { Snapshot, Task } from "./types";

type Delta = [number, [number, Task][]];
export function useQueueUpdates(
  set: Dispatch<SetStateAction<Snapshot>>,
  refresh: () => Promise<void>,
) {
  useEffect(() => {
    if (!isTauri()) return;
    let active = true,
      timer = 0;
    let pending: Delta[] = [];
    const flush = () => {
      timer = 0;
      const events = pending;
      pending = [];
      set((prev) => {
        let revision = prev.revision;
        let tasks = prev.tasks;
        for (const [rev, changes] of events) {
          if (rev <= revision) continue;
          if (
            rev !== revision + 1 ||
            changes.some(([i, t]) => tasks[i]?.id !== t.id)
          ) {
            queueMicrotask(() => {
              if (active) void refresh();
            });
            return prev;
          }
          if (tasks === prev.tasks) tasks = tasks.slice();
          for (const [i, t] of changes) tasks[i] = t;
          revision = rev;
        }
        return revision === prev.revision ? prev : { ...prev, tasks, revision };
      });
    };
    const off = listen<Delta>("queue-delta", ({ payload }) => {
      if (!active) return;
      pending.push(payload);
      if (!timer) timer = window.setTimeout(flush, 70);
    });
    return () => {
      active = false;
      clearTimeout(timer);
      void off.then((f) => f());
    };
  }, [set, refresh]);
}
