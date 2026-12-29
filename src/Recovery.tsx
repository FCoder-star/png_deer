import { useEffect, useState, useRef } from "react";
import type { Task } from "./types";
const key = "pngdeer.pending.v1";
function read(): string[] {
  try {
    const value = JSON.parse(localStorage.getItem(key) ?? "[]");
    return Array.isArray(value) && value.every((p) => typeof p === "string")
      ? value
      : [];
  } catch {
    return [];
  }
}
export default function Recovery({
  tasks,
  restore,
  locked,
}: {
  tasks: Task[];
  restore: (paths: string[]) => Promise<boolean | undefined>;
  locked: boolean;
}) {
  const [pending, setPending] = useState(read);
  const [enabled, setEnabled] = useState(() => {
    try {
      return localStorage.getItem(key) !== null;
    } catch {
      return false;
    }
  });
  const [error, setError] = useState(false);
  const lastWrite = useRef(0);
  useEffect(() => {
    if (!enabled) {
      try {
        localStorage.removeItem(key);
        setError(false);
      } catch {
        setError(true);
      }
      return;
    }
    if (pending.length && !tasks.length) return;
    const save = () => {
      try {
        localStorage.setItem(
          key,
          JSON.stringify(
            Array.from(
              new Set([
                ...pending,
                ...tasks
                  .filter(
                    (t) => t.status === "waiting" || t.status === "processing",
                  )
                  .map((t) => t.path),
              ]),
            ),
          ),
        );
        lastWrite.current = Date.now();
        setError(false);
      } catch {
        setError(true);
      }
    };
    const delay = tasks.some((t) => t.status === "processing")
      ? Math.max(0, 1000 - (Date.now() - lastWrite.current))
      : 0;
    const timer = window.setTimeout(save, delay);
    window.addEventListener("pagehide", save);
    return () => {
      window.clearTimeout(timer);
      window.removeEventListener("pagehide", save);
    };
  }, [tasks, pending, enabled]);
  return (
    <div>
      <label className="check-row">
        <input
          type="checkbox"
          checked={enabled}
          onChange={(e) => {
            setEnabled(e.target.checked);
            setPending([]);
          }}
        />
        在本机记住未完成图片路径
      </label>
      {enabled && pending.length > 0 && (
        <>
          <button
            className="text-button"
            disabled={locked}
            onClick={async () => {
              if (await restore(pending)) setPending([]);
            }}
          >
            重新导入上次的 {pending.length} 张图片
          </button>
          <button
            className="text-button"
            disabled={locked}
            onClick={() => setPending([])}
          >
            清除旧记录
          </button>
        </>
      )}
      {error && <small>未能保存恢复记录</small>}
    </div>
  );
}
