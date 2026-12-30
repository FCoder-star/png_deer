import { useEffect, useRef, useState, type ReactNode } from "react";
import type { Task } from "./types";

const ROW_HEIGHT = 69;
const OVERSCAN = 5;

export default function VirtualRows({
  tasks,
  children,
}: {
  tasks: Task[];
  children: (t: Task) => ReactNode;
}) {
  const containerRef = useRef<HTMLDivElement>(null);
  const [viewportHeight, setViewportHeight] = useState(600);
  const [startRow, setStartRow] = useState(0);
  const rafRef = useRef(0);

  useEffect(() => {
    const el = containerRef.current;
    if (!el) return;
    const updateHeight = () => {
      const h = el.clientHeight || 600;
      setViewportHeight((prev) => (Math.abs(prev - h) > 4 ? h : prev));
    };
    updateHeight();
    const ro = new ResizeObserver(updateHeight);
    ro.observe(el);
    return () => {
      ro.disconnect();
      cancelAnimationFrame(rafRef.current);
    };
  }, []);

  const visibleCount = Math.max(12, Math.ceil(viewportHeight / ROW_HEIGHT) + OVERSCAN * 2);
  const maxStart = Math.max(0, tasks.length - visibleCount);
  const start = Math.min(startRow, maxStart);
  const end = Math.min(tasks.length, start + visibleCount);

  const onScroll = (scrollTop: number) => {
    if (rafRef.current) return;
    rafRef.current = requestAnimationFrame(() => {
      rafRef.current = 0;
      const next = Math.max(0, Math.floor(scrollTop / ROW_HEIGHT) - OVERSCAN);
      setStartRow((prev) => (prev === next ? prev : next));
    });
  };

  return (
    <div
      ref={containerRef}
      className="table-body"
      onScroll={(e) => onScroll(e.currentTarget.scrollTop)}
    >
      <div style={{ height: start * ROW_HEIGHT }} />
      {tasks.slice(start, end).map(children)}
      <div style={{ height: (tasks.length - end) * ROW_HEIGHT }} />
      {!tasks.length && (
        <div className="filtered-empty">没有符合条件的任务</div>
      )}
    </div>
  );
}
