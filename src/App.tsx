import Landscape from "./Landscape";
import VirtualRows from "./VirtualRows";
import { useQueueUpdates } from "./useQueueUpdates";
import BatchStats from "./BatchStats";
import Recovery from "./Recovery";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { open } from "@tauri-apps/plugin-dialog";
import Icon from "./Icon";
import Preview from "./Preview";
import TaskRow, { type TaskMenu } from "./TaskRow";
import CompressionProgress from "./CompressionProgress";
import HeaderParticles from "./HeaderParticles";
import FormatSettings from "./FormatSettings";
import {
  bytes,
  defaults,
  emptySnapshot,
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
  useQueueUpdates(setSnapshot, refresh);
  const [reason, setReason] = useState("");
  const [menu, setMenu] = useState<TaskMenu | null>(null);
  const command = useCallback(
    async (name: string, args?: Record<string, unknown>) => {
      if (!native) {
        setNotice("当前是界面预览。请在桌面 App 中导入和压缩图片。");
        return false;
      }
      try {
        setError("");
        await invoke(name, args);
        return true;
      } catch (e) {
        setError(String(e));
        return false;
      }
    },
    [],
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
        return !imported.report.cancelled;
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
    if (
      settings.speed !== "lossless" &&
      settings.target !== null &&
      !targetText.trim()
    )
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
  const {
    completedCount,
    failures,
    waiting,
    totalBefore,
    saved,
    errors,
    finished,
  } = useMemo(() => {
    let completedCount = 0;
    let failures = 0;
    let waiting = 0;
    let finished = 0;
    let totalBefore = 0;
    let totalAfter = 0;
    const errorSet = new Set<string>();
    for (const t of snapshot.tasks) {
      switch (t.status) {
        case "completed":
          completedCount += 1;
          finished += 1;
          totalBefore += t.bytes;
          totalAfter += t.outputBytes ?? t.bytes;
          break;
        case "failed":
          failures += 1;
          finished += 1;
          if (t.error) errorSet.add(t.error);
          break;
        case "skipped":
          finished += 1;
          break;
        case "waiting":
          waiting += 1;
          break;
      }
    }
    return {
      completedCount,
      failures,
      waiting,
      totalBefore,
      saved: Math.max(0, totalBefore - totalAfter),
      errors: Array.from(errorSet),
      finished,
    };
  }, [snapshot.tasks]);
  const visible = useMemo(() => {
    if (filter === "all") return snapshot.tasks;
    const filterByReason = filter === "failed" && errors.includes(reason);
    return snapshot.tasks.filter(
      (t) => t.status === filter && (!filterByReason || t.error === reason),
    );
  }, [snapshot.tasks, filter, reason, errors]);
  const locked = busy || snapshot.scanning || snapshot.running;
  const previewTask = useMemo(
    () =>
      preview
        ? snapshot.tasks.find((task) => task.id === preview.id)
        : undefined,
    [preview, snapshot.tasks],
  );
  return (
    <div
      className="app-shell"
      onClick={menu ? () => setMenu(null) : undefined}
      onKeyDown={(e) => {
        if (e.key === "Escape" && menu) setMenu(null);
      }}
      onWheelCapture={menu ? () => setMenu(null) : undefined}
    >
      {menu && (
        <div className="task-menu" style={{ left: menu.x, top: menu.y }}>
          <button onClick={() => setPreview(menu.task)}>预览图片</button>
          <button
            onClick={() => void command("reveal_source", { id: menu.task.id })}
          >
            定位原图
          </button>
          <button
            onClick={() =>
              void navigator.clipboard
                .writeText(menu.task.path)
                .catch(() => setError("复制失败"))
            }
          >
            复制原图路径
          </button>
          {menu.task.outputPath && (
            <button
              onClick={() =>
                void command("reveal_output", { id: menu.task.id })
              }
            >
              定位输出
            </button>
          )}
          <button
            disabled={
              locked ||
              menu.task.status === "skipped" ||
              menu.task.outputPath === menu.task.path
            }
            onClick={() => void command("requeue", { id: menu.task.id })}
          >
            按新设置重新排队
          </button>
        </div>
      )}
      <header className="app-header">
        <a className="brand" href="#" aria-label="PNGDeer 首页">
          <span className="brand-mark">
            <img
              src={new URL("../src-tauri/app-icon.svg", import.meta.url).href}
              alt=""
            />
          </span>
          <span>
            <span className="wordmark">
              PNG<span className="brand-light">Deer</span>
            </span>
            <small>让图片轻一点</small>
          </span>
        </a>
        {snapshot.running ? (
          <CompressionProgress
            paused={snapshot.paused}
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
            {!snapshot.tasks.length && <Landscape />}
            <div className="drop-illustration" aria-hidden="true">
              <div className="file-card back" />
              <div className="file-card front">
                <svg viewBox="0 0 58 48" width="58" height="48">
                  <rect width="58" height="48" fill="#ffcdbb" />
                  <circle cx="41" cy="13" r="7" fill="#fff4b8" />
                  <path fill="#b198dd" d="M0 32L19 12 44 39H0Z" />
                  <path
                    fill="white"
                    d="M12 19L19 12 26 20 20 18 17 21 16 18Z"
                  />
                  <path
                    fill="#7565c8"
                    d="M0 43L17 32 24 35 44 23 58 32V48H0Z"
                  />
                  <path fill="#393b81" d="M0 33Q14 35 38 48H0Z" />
                </svg>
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
                  : "支持批量添加图片或整个文件夹"}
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
                  onClick={() =>
                    void command("retry_failed", {
                      reason:
                        filter === "failed" && errors.includes(reason)
                          ? reason
                          : null,
                    })
                  }
                >
                  <Icon name="refresh" size={14} />
                  {filter === "failed" && errors.includes(reason)
                    ? "重试此类"
                    : "重试失败"}
                </button>
              )}
              <button
                className="text-button"
                disabled={!completedCount || locked}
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
              {filter === "failed" && errors.length > 0 && (
                <select
                  aria-label="失败原因"
                  className="failure-reason"
                  value={errors.includes(reason) ? reason : ""}
                  onChange={(e) => setReason(e.target.value)}
                >
                  <option value="">所有失败原因</option>
                  {errors.map((e) => (
                    <option key={e}>{e}</option>
                  ))}
                </select>
              )}
              <div className="task-table">
                <div className="table-header">
                  <span>图片</span>
                  <span>原始大小</span>
                  <span>压缩后</span>
                  <span>使用策略</span>
                  <span>状态</span>
                  <span />
                </div>
                <VirtualRows key={filter + reason} tasks={visible}>
                  {(task) => (
                    <TaskRow
                      key={task.id}
                      task={task}
                      selected={selected === task.id}
                      locked={locked}
                      setMenu={setMenu}
                      setSelected={setSelected}
                      setPreview={setPreview}
                      command={command}
                    />
                  )}
                </VirtualRows>
              </div>
            </>
          ) : (
            <div className="queue-empty">
              <div className="empty-lines">
                <i />
                <i />
                <i />
              </div>
              <span>添加图片后，可在这里查看压缩进度</span>
            </div>
          )}
        </section>
        <aside className="settings-panel">
          <div className="settings-title">
            <div>
              <Icon name="settings" />
              <h2>压缩模式</h2>
            </div>
          </div>
          <div className="preset-grid" role="group" aria-label="压缩模式">
            {(
              [
                ["smart", "智能压缩"],
                ["custom", "自定义"],
                ["lossless", "无损优先"],
                ["small", "体积优先"],
              ] as const
            ).map(([mode, title]) => (
              <button
                key={mode}
                aria-pressed={settings.mode === mode}
                onClick={() => {
                  const next = { ...settings, mode };
                  if (mode !== "custom") {
                    if (
                      next.target !== null &&
                      (!Number.isFinite(next.target) ||
                        next.target < 0 ||
                        next.target > 100)
                    ) {
                      next.target = null;
                      setTargetText("85");
                    }
                    if (
                      !Number.isInteger(next.jpeg.quality) ||
                      next.jpeg.quality < 1 ||
                      next.jpeg.quality > 100
                    )
                      next.jpeg = defaults.jpeg;
                    if (
                      !Number.isInteger(next.webp.quality) ||
                      next.webp.quality < 0 ||
                      next.webp.quality > 100
                    )
                      next.webp = {
                        ...next.webp,
                        quality: defaults.webp.quality,
                      };
                  }
                  setSettings(next);
                }}
              >
                {title}
              </button>
            ))}
          </div>
          <p className="preset-help">
            {
              {
                smart:
                  "自动分析每张图片。扁平少色与透明图优先无损，已量化的高纹理 PNG-8 会尝试二次索引优化，照片按细节调整质量，WebP 保持原编码类型。",
                custom:
                  "分别设置三种格式的参数。混合导入时，各格式使用对应的设置。",
                lossless:
                  "PNG 和 WebP 使用无损编码，JPEG 保留原始字节。文件元数据可能变化。",
                small:
                  "PNG 使用较低的感知目标，JPEG 质量 74，WebP 使用有损质量 70，可能损失细节。",
              }[settings.mode]
            }
          </p>
          <label className="extra-option">
            目标上限 KB
            <input
              type="number"
              min="1"
              max="131072"
              placeholder="可选"
              value={settings.sizeKb ?? ""}
              onChange={(e) =>
                setSettings({
                  ...settings,
                  sizeKb: e.target.value ? Number(e.target.value) : null,
                })
              }
            />
          </label>
          {settings.sizeKb !== null && (
            <small>
              {settings.mode === "lossless"
                ? "不降低质量，未达标不写入。"
                : "允许逐步降低有损质量，最多降 30 点。未达标不写入。"}
            </small>
          )}
          {settings.mode === "custom" && (
            <FormatSettings
              settings={settings}
              onChange={setSettings}
              targetText={targetText}
              onTargetTextChange={setTargetText}
            />
          )}
          <label
            className="check-row png-depth-option"
            title="转为 8 位可能损失颜色精度。"
          >
            <input
              type="checkbox"
              checked={settings.allow16Bit}
              onChange={(e) =>
                setSettings({ ...settings, allow16Bit: e.target.checked })
              }
            />
            允许导入 16 位 PNG<span className="depth-note">有损时转 8 位</span>
          </label>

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
                <label className="check-row">
                  <input
                    type="checkbox"
                    checked={settings.backup}
                    onChange={(e) =>
                      setSettings({ ...settings, backup: e.target.checked })
                    }
                  />
                  覆盖前保留 .bak 备份（重名中止）
                </label>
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
              <Recovery
                tasks={snapshot.tasks}
                locked={locked}
                restore={importPaths}
              />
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
              {completedCount
                ? `${completedCount} 张已完成 · 总体积减少 ${totalBefore ? ((saved / totalBefore) * 100).toFixed(1) : "0.0"}%`
                : "所有图片在本地处理，安全且私密"}
            </span>
          </div>
        </div>
        <div className="batch-controls">
          {snapshot.tasks.length > 0 && (
            <div className="batch-progress">
              <span>
                {finished} / {snapshot.tasks.length} 已处理
                {snapshot.running && !snapshot.paused && (
                  <BatchStats
                    finished={finished}
                    total={snapshot.tasks.length}
                  />
                )}
              </span>
              <progress max={snapshot.tasks.length} value={finished} />
            </div>
          )}
          {snapshot.running && !snapshot.stopping && (
            <button
              className="text-button"
              onClick={() => void command("pause_queue")}
            >
              {snapshot.paused ? "继续" : "暂停"}
            </button>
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
              完成已启动的图片后退出。仅开启路径记录时可重新导入剩余任务。已确认的原图覆盖不会撤销。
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
