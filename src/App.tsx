import { useCallback, useEffect, useRef, useState } from "react";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { open } from "@tauri-apps/plugin-dialog";
import Icon from "./Icon";
import Preview from "./Preview";
import Thumbnail from "./Thumbnail";
import CompressionProgress from "./CompressionProgress";
import HeaderParticles from "./HeaderParticles";
import FormatSettings from "./FormatSettings";
import {
  bytes,
  defaults,
  emptySnapshot,
  outcomeNames,
  statusNames,
  formatNames,
  normalizeSettings,
  importSummary,
  validateSettings,
} from "./types";
import type {
  ImportReport,
  ImportResult,
  Settings,
  Snapshot,
  Task,
} from "./types";
const native = isTauri();
export default function App() {
  const [snapshot, setSnapshot] = useState<Snapshot>(emptySnapshot);
  const [settings, setSettings] = useState<Settings>(defaults);
  const [busy, setBusy] = useState(false);
  const [dragging, setDragging] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [importReport, setImportReport] = useState<ImportReport | null>(null);
  const [filter, setFilter] = useState("all");
  const [preview, setPreview] = useState<Task | null>(null);
  const [closePrompt, setClosePrompt] = useState(false);
  const [overwriteCount, setOverwriteCount] = useState(0);
  const [overwritePrompt, setOverwritePrompt] = useState<Settings | null>(null);
  const [quitWhenIdle, setQuitWhenIdle] = useState(false);
  const [selected, setSelected] = useState<string | null>(null);
  const [targetText, setTargetText] = useState("85");
  const settingsRef = useRef(settings);
  settingsRef.current = settings;
  const stateRef = useRef(snapshot);
  stateRef.current = snapshot;
  const busyRef = useRef(busy);
  busyRef.current = busy;
  const quittingRef = useRef(false);
  const acceptSnapshot = useCallback(
    (next: Snapshot) =>
      setSnapshot((current) =>
        next.revision >= current.revision ? next : current,
      ),
    [],
  );
  const refresh = useCallback(async () => {
    if (native) acceptSnapshot(await invoke<Snapshot>("get_snapshot"));
  }, [acceptSnapshot]);
  const command = useCallback(
    async (name: string, args?: Record<string, unknown>) => {
      if (!native) {
        setNotice("当前是界面预览。请在桌面 App 中导入和压缩图片。");
        return false;
      }
      try {
        setError("");
        await invoke(name, args);
        await refresh();
        return true;
      } catch (e) {
        setError(String(e));
        return false;
      }
    },
    [refresh],
  );
  const importPaths = useCallback(
    async (paths: string[]) => {
      if (
        stateRef.current.running ||
        stateRef.current.scanning ||
        busyRef.current
      )
        return;
      const problem = validateSettings(settingsRef.current);
      if (problem) {
        setError(problem);
        return;
      }
      setBusy(true);
      busyRef.current = true;
      setNotice("");
      setImportReport(null);
      setError("");
      try {
        const imported = await invoke<ImportResult>("import_paths", {
          paths,
          settings: settingsRef.current,
        });
        acceptSnapshot(imported.snapshot);
        setNotice(importSummary(imported.report));
        setImportReport(imported.report);
      } catch (e) {
        setError(String(e));
      } finally {
        busyRef.current = false;
        setBusy(false);
        setDragging(false);
      }
    },
    [acceptSnapshot],
  );
  useEffect(() => {
    if (!native) return;
    let active = true;
    const cleanups: Array<() => void> = [];
    const keep = (f: () => void) => {
      if (active) cleanups.push(f);
      else f();
    };
    void invoke<Snapshot>("get_snapshot")
      .then((s) => {
        if (active) {
          acceptSnapshot(s);
          setSettings(normalizeSettings(s.settings));
          setTargetText(String(s.settings.target ?? 85));
        }
      })
      .catch((e) => {
        if (active) setError(String(e));
      });
    void listen("exit-requested", () => {
      if (active) setClosePrompt(true);
    }).then(keep);
    void listen<Snapshot>("queue-update", (e) => {
      if (active) acceptSnapshot(e.payload);
    }).then(keep);
    void getCurrentWindow()
      .onDragDropEvent((e) => {
        if (!active) return;
        if (e.payload.type === "enter" || e.payload.type === "over")
          setDragging(true);
        else if (e.payload.type === "leave") setDragging(false);
        else if (e.payload.type === "drop") {
          setDragging(false);
          void importPaths(e.payload.paths);
        }
      })
      .then(keep);
    void getCurrentWindow()
      .onCloseRequested((e) => {
        if (
          (stateRef.current.running ||
            stateRef.current.scanning ||
            busyRef.current) &&
          !quittingRef.current
        ) {
          e.preventDefault();
          setClosePrompt(true);
        }
      })
      .then(keep);
    return () => {
      active = false;
      cleanups.forEach((f) => f());
    };
  }, [importPaths, acceptSnapshot]);
  useEffect(() => {
    if (quitWhenIdle && !snapshot.running && !snapshot.scanning && !busy) {
      quittingRef.current = true;
      void getCurrentWindow().close();
    }
  }, [quitWhenIdle, snapshot.running, snapshot.scanning, busy]);
  const choose = async (directory = false) => {
    if (!native) {
      setNotice("当前是界面预览。文件选择与压缩在桌面 App 中可用。");
      return;
    }
    try {
      const result = await open({
        directory,
        multiple: true,
        ...(!directory
          ? {
              filters: [
                {
                  name: "图片（PNG、JPEG、WebP）",
                  extensions: ["png", "jpg", "jpeg", "webp"],
                },
              ],
            }
          : {}),
      });
      if (result) await importPaths(Array.isArray(result) ? result : [result]);
    } catch (e) {
      setError(String(e));
    }
  };
  const outputFolder = async () => {
    if (!native) {
      setNotice("输出目录将在桌面 App 中通过系统窗口选择。");
      return;
    }
    try {
      const p = await open({ directory: true, multiple: false });
      if (typeof p === "string") {
        await invoke("check_output_directory", { directory: p });
        setSettings({
          ...settingsRef.current,
          outputMode: "directory",
          outputDir: p,
          suffix: "",
        });
        setError("");
      }
    } catch (e) {
      setError(String(e));
    }
  };
  const validate = () => {
    if (settings.target !== null && !targetText.trim())
      return "PNG 感知质量目标不能为空。";
    return validateSettings(settings);
  };
  const save = async () => {
    const problem = validate();
    if (problem) {
      setError(problem);
      return;
    }
    const saved = await command("save_settings", { settings });
    if (saved) {
      setImportReport(null);
      setNotice("设置已保存。运行中的批次不受影响。");
    }
  };
  const startWithSettings = async (
    batchSettings: Settings,
    confirmOverwrite = false,
  ) => {
    if (!native) {
      await command("start_queue", {
        settings: batchSettings,
        confirmOverwrite,
      });
      return;
    }
    setBusy(true);
    try {
      setError("");
      await invoke("start_queue", {
        settings: batchSettings,
        confirmOverwrite,
      });
      setOverwritePrompt(null);
      await refresh();
    } catch (e) {
      if (String(e).startsWith("CONFIRM_OVERWRITE:")) {
        setOverwriteCount(Number(String(e).split(":")[1]));
        setOverwritePrompt(batchSettings);
      } else {
        setOverwritePrompt(null);
        setError(String(e));
      }
    } finally {
      setBusy(false);
    }
  };
  const start = async () => {
    const problem = validate();
    if (problem) {
      setError(problem);
      return;
    }
    await startWithSettings(structuredClone(settings));
  };
  const completed = snapshot.tasks.filter((t) => t.status === "completed");
  const failures = snapshot.tasks.filter((t) => t.status === "failed").length;
  const waiting = snapshot.tasks.filter((t) => t.status === "waiting").length;
  const totalBefore = completed.reduce((sum, t) => sum + t.bytes, 0);
  const totalAfter = completed.reduce(
    (sum, t) => sum + (t.outputBytes ?? t.bytes),
    0,
  );
  const saved = Math.max(0, totalBefore - totalAfter);
  const visible = snapshot.tasks.filter(
    (t) => filter === "all" || t.status === filter,
  );
  const finished = snapshot.tasks.filter((t) =>
    ["completed", "failed", "skipped"].includes(t.status),
  ).length;
  const locked = busy || snapshot.scanning || snapshot.running;
  const previewTask = preview
    ? snapshot.tasks.find((task) => task.id === preview.id)
    : undefined;
  return (
    <div className="app-shell">
      <header className="app-header">
        <a className="brand" href="#" aria-label="PNGDeer 首页">
          <span className="brand-mark">
            <img
              src={new URL("../src-tauri/app-icon.svg", import.meta.url).href}
              alt=""
            />
          </span>
          <span>
            PNG<span className="brand-light">Deer</span>
            <small>让图片轻一点</small>
          </span>
        </a>
        {snapshot.running ? (
          <CompressionProgress
            finished={finished}
            total={snapshot.tasks.length}
            stopping={snapshot.stopping}
          />
        ) : (
          <HeaderParticles />
        )}
        <div className="header-right">
          <span className="privacy-pill">
            <span className="status-dot" />
            本地处理 · 无需上传
          </span>
          <span className="version">DESKTOP / 0.1</span>
        </div>
      </header>
      <main className="workspace">
        <section className="main-panel">
          {!native && (
            <div className="browser-banner">
              <Icon name="info" />
              <span>桌面界面预览 · 实际压缩请使用 macOS / Windows App</span>
            </div>
          )}
          {error && (
            <div className="alert error" role="alert">
              <Icon name="warning" />
              <span>{error}</span>
              <button aria-label="关闭错误提示" onClick={() => setError("")}>
                <Icon name="x" size={16} />
              </button>
            </div>
          )}
          {notice && (
            <div className="alert notice" role="status">
              <Icon name="info" />
              <div className="import-notice-content">
                <span>{notice}</span>
                {importReport && importReport.issues.length > 0 && (
                  <details className="import-issues">
                    <summary>查看导入详情</summary>
                    <ul>
                      {importReport.issues.map((issue, index) => (
                        <li key={`${issue.path}:${index}`}>
                          <strong>{issue.message}</strong>
                          <span>{issue.path}</span>
                        </li>
                      ))}
                    </ul>
                    {importReport.omittedIssues > 0 && (
                      <p>另有 {importReport.omittedIssues} 条未展开。</p>
                    )}
                  </details>
                )}
              </div>
              <button aria-label="关闭提示" onClick={() => setNotice("")}>
                <Icon name="x" size={16} />
              </button>
            </div>
          )}
          <div
            className={`drop-area ${dragging ? "dragging" : ""} ${snapshot.tasks.length ? "compact" : ""}`}
            onDragOver={(e) => {
              e.preventDefault();
              if (!native) setDragging(true);
            }}
            onDragLeave={() => setDragging(false)}
            onDrop={(e) => {
              e.preventDefault();
              setDragging(false);
              if (!native)
                setNotice(
                  "浏览器预览不执行文件处理。请在桌面 App 中拖入 PNG、JPG/JPEG 或 WebP 图片。",
                );
            }}
          >
            <div className="drop-illustration">
              <div className="file-card back" />
              <div className="file-card front">
                <Icon name="image" size={33} />
                <span>IMG</span>
              </div>
              <div className="plus-bubble">
                <Icon name="plus" size={17} />
              </div>
            </div>
            <div className="drop-copy">
              <h2>
                {busy || snapshot.scanning
                  ? "正在扫描图片…"
                  : dragging
                    ? "松开，开始添加图片"
                    : snapshot.tasks.length
                      ? "继续添加图片"
                      : "把图片拖到这里"}
              </h2>
              <p>
                {snapshot.running
                  ? "当前批次完成后可继续添加"
                  : "支持多张图片或整个文件夹，覆盖原图前需确认"}
              </p>
            </div>
            <div className="drop-buttons">
              {(busy || snapshot.scanning) && (
                <button
                  className="button"
                  onClick={() => void command("cancel_scan")}
                >
                  取消扫描
                </button>
              )}
              <button
                className="button primary"
                disabled={locked}
                onClick={() => void choose()}
              >
                <Icon name="plus" />
                选择图片
              </button>
              <button
                className="button"
                disabled={locked}
                onClick={() => void choose(true)}
              >
                <Icon name="folder" />
                添加文件夹
              </button>
            </div>
            {!snapshot.tasks.length && (
              <span className="drop-footnote">
                PNG · JPG / JPEG · WebP · 静态图片，保持原格式
              </span>
            )}
          </div>
          <div className="queue-heading">
            <div className="queue-title">
              <h2>处理队列</h2>
              <span className="count">{snapshot.tasks.length}</span>
            </div>
            <div className="queue-actions">
              {failures > 0 && (
                <button
                  className="text-button"
                  disabled={locked}
                  onClick={() => void command("retry_failed")}
                >
                  <Icon name="refresh" size={14} />
                  重试失败
                </button>
              )}
              <button
                className="text-button"
                disabled={!completed.length || locked}
                onClick={() => void command("clear_completed")}
              >
                <Icon name="trash" size={14} />
                清空已完成
              </button>
            </div>
          </div>
          {snapshot.tasks.length > 0 ? (
            <>
              <div className="filter-tabs">
                {[
                  ["all", "全部"],
                  ["waiting", "等待"],
                  ["completed", "完成"],
                  ["failed", "失败"],
                  ["skipped", "跳过"],
                ].map(([v, l]) => (
                  <button
                    key={v}
                    className={filter === v ? "active" : ""}
                    onClick={() => setFilter(v)}
                  >
                    {l}
                  </button>
                ))}
              </div>
              <div className="task-table">
                <div className="table-header">
                  <span>图片</span>
                  <span>原始大小</span>
                  <span>压缩后</span>
                  <span>状态</span>
                  <span />
                </div>
                <div className="table-body">
                  {visible.map((task) => (
                    <div
                      className={`task-row ${selected === task.id ? "selected" : ""}`}
                      key={task.id}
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
                        className={`task-status ${task.status} ${task.outcome === "miss" ? "warning" : ""}`}
                        title={task.error || ""}
                      >
                        <span
                          className={
                            task.status === "processing"
                              ? "spinner"
                              : "status-dot"
                          }
                        />
                        {task.status === "completed"
                          ? (task.bitDepth === 16 &&
                            task.outputBitDepth != null &&
                            task.outputBitDepth !== 16
                              ? "已转 8 位 · "
                              : "") +
                            (outcomeNames[task.outcome ?? "hit"] || "已完成")
                          : statusNames[task.status]}
                        {task.error && <small>{task.error}</small>}
                      </span>
                      <div className="row-actions">
                        {task.outputPath && (
                          <button
                            className="icon-button"
                            title="在文件夹中显示"
                            aria-label={`定位 ${task.name}`}
                            onClick={() =>
                              void command("reveal_output", { id: task.id })
                            }
                          >
                            <Icon name="folder" size={16} />
                          </button>
                        )}
                        {task.status !== "processing" && (
                          <button
                            className="icon-button"
                            disabled={snapshot.running}
                            title="移除任务"
                            aria-label={`移除 ${task.name}`}
                            onClick={() =>
                              void command("remove_task", { id: task.id })
                            }
                          >
                            <Icon name="x" size={15} />
                          </button>
                        )}
                      </div>
                    </div>
                  ))}
                  {!visible.length && (
                    <div className="filtered-empty">没有符合条件的任务</div>
                  )}
                </div>
              </div>
            </>
          ) : (
            <div className="queue-empty">
              <div className="empty-lines">
                <i />
                <i />
                <i />
              </div>
              <span>还没有图片，添加后会显示在这里</span>
            </div>
          )}
        </section>
        <aside className="settings-panel">
          <div className="settings-title">
            <div>
              <Icon name="settings" />
              <h2>画质设置</h2>
            </div>
          </div>
          <FormatSettings
            settings={settings}
            onChange={setSettings}
            targetText={targetText}
            onTargetTextChange={setTargetText}
          />
          <div
            className="shared-settings"
            role="group"
            aria-labelledby="shared-settings-title"
          >
            <div className="shared-settings-heading">
              <h2 id="shared-settings-title">通用设置</h2>
              <span>所有格式共用</span>
            </div>
            <section className="setting-section">
              <h3>保存位置</h3>
              <div className="radio-options">
                <label>
                  <input
                    type="radio"
                    name="output"
                    checked={settings.outputMode === "directory"}
                    onChange={() => void outputFolder()}
                  />
                  <span>输出到指定目录</span>
                </label>
                <label>
                  <input
                    type="radio"
                    name="output"
                    checked={settings.outputMode === "overwrite"}
                    onChange={() =>
                      setSettings({
                        ...settings,
                        outputMode: "overwrite",
                        outputDir: null,
                        suffix: "",
                      })
                    }
                  />
                  <span>直接覆盖原图</span>
                </label>
                <label>
                  <input
                    type="radio"
                    name="output"
                    checked={settings.outputMode === "suffix"}
                    onChange={() =>
                      setSettings({
                        ...settings,
                        outputMode: "suffix",
                        outputDir: null,
                        suffix: settings.suffix || "_compressed",
                      })
                    }
                  />
                  <span>保存到原目录并增加后缀</span>
                </label>
              </div>
              {settings.outputMode === "directory" && (
                <>
                  <button
                    className="folder-picker"
                    title={settings.outputDir ?? "选择目录"}
                    onClick={() => void outputFolder()}
                  >
                    <Icon name="folder" />
                    <span>{settings.outputDir || "选择输出目录"}</span>
                    <Icon name="chevron" size={14} />
                  </button>
                  <p className="setting-help">
                    不能选择任何源目录。同名文件自动编号。
                  </p>
                  <label className="check-row">
                    <input
                      type="checkbox"
                      checked={settings.preserveStructure}
                      onChange={(e) =>
                        setSettings({
                          ...settings,
                          preserveStructure: e.target.checked,
                        })
                      }
                    />
                    保留子文件夹结构
                  </label>
                </>
              )}
              {settings.outputMode === "overwrite" && (
                <p className="setting-help">
                  开始前需确认，压缩结果将替换原图。
                </p>
              )}
              {settings.outputMode === "suffix" && (
                <label className="input-label">
                  文件名后缀
                  <input
                    value={settings.suffix}
                    maxLength={60}
                    onChange={(e) =>
                      setSettings({ ...settings, suffix: e.target.value })
                    }
                    placeholder="_compressed"
                  />
                </label>
              )}
            </section>
            <section className="setting-section import-options">
              <h3>导入选项</h3>
              <label className="check-row">
                <input
                  type="checkbox"
                  checked={settings.recursive}
                  onChange={(e) =>
                    setSettings({ ...settings, recursive: e.target.checked })
                  }
                />
                包含子文件夹
              </label>
            </section>
          </div>
          <button className="button save-settings" onClick={() => void save()}>
            <Icon name="check" size={16} />
            保存偏好设置
          </button>
        </aside>
      </main>
      <footer className="bottom-bar">
        <div className="batch-summary">
          <div className="summary-icon">
            <Icon name="download" size={20} />
          </div>
          <div>
            <strong>
              {saved > 0
                ? `已节省 ${bytes(saved)}`
                : snapshot.running
                  ? "正在为图片减负"
                  : snapshot.tasks.length
                    ? `${waiting} 张图片等待处理`
                    : "准备好，开始减负"}
            </strong>
            <span>
              {completed.length
                ? `${completed.length} 张已完成 · 总体积减少 ${totalBefore ? ((saved / totalBefore) * 100).toFixed(1) : "0.0"}%`
                : "所有图片在本地处理，安全且私密"}
            </span>
          </div>
        </div>
        <div className="batch-controls">
          {snapshot.tasks.length > 0 && (
            <div className="batch-progress">
              <span>
                {finished} / {snapshot.tasks.length} 已处理
              </span>
              <progress max={snapshot.tasks.length} value={finished} />
            </div>
          )}
          {snapshot.running ? (
            <button
              className="button primary start-button"
              disabled={snapshot.stopping}
              onClick={() => void command("stop_queue")}
            >
              <Icon name="stop" />
              {snapshot.stopping ? "正在停止…" : "停止队列"}
            </button>
          ) : (
            <button
              className="button primary start-button"
              disabled={!waiting || busy || snapshot.scanning}
              onClick={() => void start()}
            >
              <Icon name="play" size={17} />
              开始压缩
              {waiting > 0 && <span className="button-count">{waiting}</span>}
            </button>
          )}
        </div>
      </footer>
      {previewTask && (
        <Preview task={previewTask} onClose={() => setPreview(null)} />
      )}
      {overwritePrompt && (
        <div
          className="modal-backdrop"
          onKeyDown={(event) => {
            if (event.key === "Escape" && !busy) setOverwritePrompt(null);
            if (event.key === "Tab") {
              const buttons =
                event.currentTarget.querySelectorAll<HTMLButtonElement>(
                  "button:not(:disabled)",
                );
              if (!buttons.length) return;
              const first = buttons[0],
                last = buttons[buttons.length - 1];
              if (event.shiftKey && document.activeElement === first) {
                event.preventDefault();
                last.focus();
              } else if (!event.shiftKey && document.activeElement === last) {
                event.preventDefault();
                first.focus();
              }
            }
          }}
        >
          <section
            className="confirm-dialog"
            role="alertdialog"
            aria-modal="true"
            aria-labelledby="overwrite-title"
            aria-describedby="overwrite-description"
          >
            <h2 id="overwrite-title">确认覆盖原图？</h2>
            <p id="overwrite-description">
              本批次有 {overwriteCount}{" "}
              张图片将写回原路径。确认后将覆盖这些原图，无法撤销；其他图片另存，同名文件自动编号。请确认已备份需要保留的原图。
            </p>
            <div>
              <button
                autoFocus
                className="button"
                disabled={busy}
                onClick={() => setOverwritePrompt(null)}
              >
                取消
              </button>
              <button
                className="button primary"
                disabled={busy}
                onClick={() => void startWithSettings(overwritePrompt, true)}
              >
                {busy ? "正在启动…" : "确认覆盖并开始"}
              </button>
            </div>
          </section>
        </div>
      )}
      {closePrompt && (
        <div className="modal-backdrop">
          <section
            className="confirm-dialog"
            role="alertdialog"
            aria-modal="true"
            aria-labelledby="close-title"
          >
            <Icon name="clock" size={28} />
            <h2 id="close-title">任务仍在处理中</h2>
            <p>
              完成当前图片后再退出，剩余队列不会保留。已确认的原图覆盖不会撤销。
            </p>
            <div>
              <button className="button" onClick={() => setClosePrompt(false)}>
                取消关闭
              </button>
              <button
                className="button primary"
                onClick={async () => {
                  setClosePrompt(false);
                  const stopped = await command(
                    snapshot.scanning ? "cancel_scan" : "stop_queue",
                  );
                  if (stopped) setQuitWhenIdle(true);
                }}
              >
                完成当前任务后退出
              </button>
            </div>
          </section>
        </div>
      )}
    </div>
  );
}
