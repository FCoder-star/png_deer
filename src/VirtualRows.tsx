import { useState, type ReactNode } from "react";
import type { Task } from "./types";
const height = 69;
export default function VirtualRows({
  tasks,
  children,
}: {
  tasks: Task[];
  children: (t: Task) => ReactNode;
}) {
  const [top, setTop] = useState(0);
  const start = Math.max(
    0,
    Math.min(tasks.length - 12, Math.floor(top / height) - 5),
  );
  const end = Math.min(tasks.length, start + 18);
  return (
    <div
      className="table-body"
      onScroll={(e) => setTop(e.currentTarget.scrollTop)}
    >
      <div style={{ height: start * height }} />
      {tasks.slice(start, end).map(children)}
      <div style={{ height: (tasks.length - end) * height }} />
      {!tasks.length && (
        <div className="filtered-empty">没有符合条件的任务</div>
      )}
    </div>
  );
}
