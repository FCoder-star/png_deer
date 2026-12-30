import { memo } from "react";
import Thumbnail from "./Thumbnail";
import Icon from "./Icon";
import {
  bytes,
  originalHint,
  outcomeNames,
  statusNames,
  formatNames,
  type Task,
} from "./types";
export type TaskMenu = { x: number; y: number; task: Task };
export default memo(function TaskRow({
  task,
  selected,
  locked,
  setMenu,
  setSelected,
  setPreview,
  command,
}: {
  task: Task;
  selected: boolean;
  locked: boolean;
  setMenu: (value: TaskMenu) => void;
  setSelected: (id: string) => void;
  setPreview: (task: Task) => void;
  command: (name: string, args?: Record<string, unknown>) => Promise<boolean>;
}) {
  const hint = originalHint(task);
  return (
    <div
      className={`task-row ${selected ? "selected" : ""}`}

      onContextMenu={(e) => {
        e.preventDefault();
        setMenu({
          x: Math.min(e.clientX, window.innerWidth - 195),
          y: Math.min(e.clientY, window.innerHeight - 220),
          task,
        });
      }}
      onClick={() => setSelected(task.id)}
    >
      <button
        className="task-file"
        title={task.path}
        onClick={() => setPreview(task)}
        disabled={!task.width}
      >
        <Thumbnail
          key={`${task.id}:${task.fingerprint}:${task.modifiedMs}`}
          task={task}
        />
        <span>
          <strong>{task.name}</strong>
          <small>
            {task.format && `${formatNames[task.format]} · `}
            {task.width
              ? `${task.displayWidth || task.width} × ${task.displayHeight || task.height}`
              : "无法读取尺寸"}
            {task.elapsedMs != null
              ? ` · ${(task.elapsedMs / 1000).toFixed(1)} 秒`
              : ""}
          </small>
        </span>
      </button>
      <span className="size-cell">{bytes(task.bytes)}</span>
      <span className="size-cell">
        {task.outputBytes != null ? (
          <>
            {bytes(task.outputBytes)}
            <small className="saved-percent">
              {task.bytes
                ? `−${Math.max(0, ((task.bytes - task.outputBytes) / task.bytes) * 100).toFixed(1)}%`
                : "—"}
            </small>
          </>
        ) : (
          "—"
        )}
      </span>
      <span
        className="strategy-cell"
        title={
          hint
            ? `${task.strategy ? `${task.strategy} · ` : ""}${hint.detail}`
            : (task.strategy ?? undefined)
        }
      >
        {task.strategy ??
          {
            waiting: "待分析",
            processing: "分析处理中",
            failed: "—",
            skipped: "已跳过",
            completed: "—",
          }[task.status]}
      </span>
      <span
        className={`task-status ${task.status} ${task.outcome === "miss" ? "warning" : ""}`}
        title={task.error || hint?.detail || ""}
      >
        <span
          className={task.status === "processing" ? "spinner" : "status-dot"}
        />
        {task.status === "completed"
          ? (task.bitDepth === 16 &&
            task.outputBitDepth != null &&
            task.outputBitDepth !== 16
              ? "已转 8 位 · "
              : "") + (outcomeNames[task.outcome ?? "hit"] || "已完成")
          : statusNames[task.status]}
        {task.error ? <small>{task.error}</small> : hint && <small>{hint.short}</small>}
      </span>
      <div className="row-actions">
        {task.outputPath && (
          <button
            className="icon-button"
            title="在文件夹中显示"
            aria-label={`定位 ${task.name}`}
            onClick={() => void command("reveal_output", { id: task.id })}
          >
            <Icon name="folder" size={16} />
          </button>
        )}
        {task.status !== "processing" && (
          <button
            className="icon-button"
            disabled={locked}
            title="移除任务"
            aria-label={`移除 ${task.name}`}
            onClick={() => void command("remove_task", { id: task.id })}
          >
            <Icon name="x" size={15} />
          </button>
        )}
      </div>
    </div>
  );
});
