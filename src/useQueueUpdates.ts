import { useEffect, type Dispatch, type SetStateAction } from "react";
import { listen } from "@tauri-apps/api/event";
import { isTauri } from "@tauri-apps/api/core";
import type { Settings, Snapshot, Task } from "./types";

type Delta = [number, [number, Task][]];
type QueueMeta = {
  running: boolean;
  stopping: boolean;
  paused: boolean;
  scanning: boolean;
  settings: Settings;
  revision: number;
};
type PendingEvent =
  | { kind: "delta"; revision: number; changes: [number, Task][] }
  | { kind: "meta"; revision: number; meta: QueueMeta };

export function useQueueUpdates(
  set: Dispatch<SetStateAction<Snapshot>>,
  refresh: () => Promise<void>,
) {
  useEffect(() => {
    if (!isTauri()) return;
    let active = true,
      timer = 0;
    let pending: PendingEvent[] = [];
    const flush = () => {
      if (timer) {
        clearTimeout(timer);
        timer = 0;
      }
      if (!pending.length) return;
      const events = pending;
      pending = [];
      if (events.length > 1) {
        events.sort((a, b) => a.revision - b.revision);
      }
      set((prev) => {
        let next = prev;
        let tasks = prev.tasks;
        for (const event of events) {
          if (event.revision <= next.revision) continue;
          if (event.revision !== next.revision + 1) {
            queueMicrotask(() => {
              if (active) void refresh();
            });
            return prev;
          }
          if (event.kind === "delta") {
            if (event.changes.some(([i, t]) => tasks[i]?.id !== t.id)) {
              queueMicrotask(() => {
                if (active) void refresh();
              });
              return prev;
            }
            if (tasks === prev.tasks) tasks = tasks.slice();
            for (const [i, t] of event.changes) tasks[i] = t;
            next = { ...next, tasks, revision: event.revision };
          } else {
            next = { ...next, ...event.meta, tasks };
          }
        }
        return next;
      });
    };
    const offDelta = listen<Delta>("queue-delta", ({ payload }) => {
      if (!active) return;
      pending.push({
        kind: "delta",
        revision: payload[0],
        changes: payload[1],
      });
      if (!timer) timer = window.setTimeout(flush, 70);
    });
    const offMeta = listen<QueueMeta>("queue-meta", ({ payload }) => {
      if (!active) return;
      pending.push({ kind: "meta", revision: payload.revision, meta: payload });
      flush();
    });
    return () => {
      active = false;
      clearTimeout(timer);
      void offDelta.then((f) => f());
      void offMeta.then((f) => f());
    };
  }, [set, refresh]);
}
