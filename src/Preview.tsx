import InspectPixels from "./InspectPixels";
import { useEffect, useRef, useState } from "react";
import { previewData } from "./previewData";
import Icon from "./Icon";
import { bytes, formatNames, originalHint, outcomeNames } from "./types";
import type { PreviewPayload, Task } from "./types";
export default function Preview({
  task,
  onClose,
}: {
  task: Task;
  onClose: () => void;
}) {
  const [original, setOriginal] = useState<PreviewPayload | null>(null);
  const [result, setResult] = useState<PreviewPayload | null>(null);
  const [error, setError] = useState("");
  const [heat, setHeat] = useState(false),
    [lens, setLens] = useState(false);
  const [split, setSplit] = useState(50);
  const [bg, setBg] = useState("checker");
  const [zoom, setZoom] = useState(0);
  const dialog = useRef<HTMLDialogElement>(null);
  const comparison = useRef<HTMLDivElement>(null);
  const moveSplit = (clientX: number) => {
    const bounds = comparison.current?.getBoundingClientRect();
    if (bounds?.width)
      setSplit(
        Math.max(
          0,
          Math.min(100, ((clientX - bounds.left) / bounds.width) * 100),
        ),
      );
  };
  const fullMode = zoom !== 0;
  const replacedSource = task.outputPath === task.path;
  useEffect(() => {
    if (!dialog.current?.open) dialog.current?.showModal();
    let active = true;
    const urls: string[] = [];
    const load = async (
      args: Parameters<typeof previewData>[0],
      key: string,
    ) => {
      const data = await previewData(args, key);
      if (active) urls.push(data.dataUrl);
      else URL.revokeObjectURL(data.dataUrl);
      return data;
    };
    setOriginal(null);
    setResult(null);
    setError("");
    void (async () => {
      try {
        const modeKey = fullMode ? "full" : 2048;
        const origKey = JSON.stringify([
          "preview",
          task.id,
          replacedSource ? "out" : "src",
          replacedSource ? task.outputPath : task.fingerprint,
          replacedSource ? task.outputBytes : task.modifiedMs,
          modeKey,
        ]);
        const origPromise = load(
          {
            id: task.id,
            output: replacedSource,
            full: fullMode,
          },
          origKey,
        );
        if (task.outputPath && !replacedSource) {
          const resKey = JSON.stringify([
            "preview",
            task.id,
            "out",
            task.outputPath,
            task.outputBytes,
            modeKey,
          ]);
          const resPromise = load(
            {
              id: task.id,
              output: true,
              full: fullMode,
            },
            resKey,
          );
          origPromise
            .then((a) => {
              if (active) setOriginal(a);
            })
            .catch(() => {});
          const [a, b] = await Promise.all([origPromise, resPromise]);
          if (!active) return;
          setOriginal(a);
          if (a.width !== b.width || a.height !== b.height)
            throw new Error("原图与输出显示尺寸不一致，无法叠加对比。");
          setResult(b);
        } else {
          const a = await origPromise;
          if (!active) return;
          setOriginal(a);
        }
      } catch (e) {
        if (active) setError(String(e));
      }
    })();
    return () => {
      active = false;
      urls.forEach((u) => URL.revokeObjectURL(u));
    };
  }, [
    task.id,
    task.fingerprint,
    task.modifiedMs,
    task.outputPath,
    task.outputBytes,
    fullMode,
    replacedSource,
  ]);
  return (
    <dialog ref={dialog} className="preview-dialog" onCancel={onClose}>
      <div className="preview-header">
        <div>
          <span className="eyebrow">
            {replacedSource ? "压缩结果" : "图片对比"}
          </span>
          <h2>{task.name}</h2>
          <p>
            {task.format && `${formatNames[task.format]} · `}
            {task.displayWidth || task.width} ×{" "}
            {task.displayHeight || task.height} px · {bytes(task.bytes)}
            {task.outputBytes != null && ` → ${bytes(task.outputBytes)}`}
          </p>
        </div>
        <button className="icon-button" aria-label="关闭预览" onClick={onClose}>
          <Icon name="x" />
        </button>
      </div>
      <div className="preview-toolbar">
        <div className="segmented">
          {[
            ["checker", "透明"],
            ["light", "浅色"],
            ["dark", "深色"],
          ].map(([v, l]) => (
            <button
              key={v}
              className={bg === v ? "active" : ""}
              onClick={() => setBg(v)}
            >
              {l}
            </button>
          ))}
        </div>
        <div className="segmented">
          {result && (
            <button
              className={heat ? "active" : ""}
              onClick={() => setHeat(!heat)}
            >
              差异图
            </button>
          )}
          <button
            className={lens ? "active" : ""}
            onClick={() => setLens(!lens)}
          >
            放大镜
          </button>
        </div>
        <label className="zoom-label">
          缩放
          <select
            value={zoom}
            onChange={(e) => setZoom(Number(e.target.value))}
          >
            <option value={0}>适应窗口</option>
            <option value={0.5}>50%</option>
            <option value={1}>100%</option>
            <option value={2}>200%</option>
          </select>
        </label>
        <span className="muted">
          {replacedSource
            ? "原图已覆盖，仅显示压缩结果"
            : result
              ? heat
                ? "越亮差异越大"
                : "拖动分界线查看差异"
              : task.outputPath && original
                ? "正在读取压缩结果…"
                : "原图预览"}
        </span>
      </div>
      <div className={`preview-canvas ${bg}`}>
        <div className="preview-scroll">
          {error ? (
            <div className="preview-message">
              <Icon name="warning" size={28} />
              <p>{error}</p>
            </div>
          ) : !original ? (
            <div className="preview-message">正在读取图片…</div>
          ) : (
            <div
              ref={comparison}
              className={`comparison ${zoom === 0 ? "fit" : ""}`}
              style={
                zoom
                  ? {
                      width: original.width * zoom,
                      height: original.height * zoom,
                    }
                  : { aspectRatio: `${original.width}/${original.height}` }
              }
            >
              <img
                src={original.dataUrl}
                alt={replacedSource ? "压缩后的图片" : "原始图片"}
                draggable={false}
                onError={() =>
                  setError("无法显示原图，文件可能已经移走或损坏。")
                }
              />
              <InspectPixels
                original={original}
                result={result}
                heat={heat}
                lens={lens}
                split={split}
              />
              {result && !heat && (
                <>
                  <img
                    className="result-image"
                    src={result.dataUrl}
                    alt="压缩后的图片"
                    draggable={false}
                    style={{ clipPath: `inset(0 0 0 ${split}%)` }}
                    onError={() =>
                      setError("无法显示输出图片，文件可能已经移走或损坏。")
                    }
                  />
                  <div
                    className="comparison-line"
                    role="slider"
                    tabIndex={0}
                    aria-label="原图与压缩后分界位置"
                    aria-valuemin={0}
                    aria-valuemax={100}
                    aria-valuenow={Math.round(split)}
                    aria-orientation="horizontal"
                    onPointerDown={(e) => {
                      if (e.button !== 0) return;
                      e.preventDefault();
                      e.currentTarget.focus();
                      e.currentTarget.setPointerCapture(e.pointerId);
                      moveSplit(e.clientX);
                    }}
                    onPointerMove={(e) => {
                      if (e.currentTarget.hasPointerCapture(e.pointerId))
                        moveSplit(e.clientX);
                    }}
                    onPointerUp={(e) => {
                      if (e.currentTarget.hasPointerCapture(e.pointerId))
                        e.currentTarget.releasePointerCapture(e.pointerId);
                    }}
                    onKeyDown={(e) => {
                      const delta = e.shiftKey ? 10 : 1;
                      if (
                        ["ArrowLeft", "ArrowRight", "Home", "End"].includes(
                          e.key,
                        )
                      ) {
                        e.preventDefault();
                        setSplit((value) =>
                          e.key === "Home"
                            ? 0
                            : e.key === "End"
                              ? 100
                              : Math.max(
                                  0,
                                  Math.min(
                                    100,
                                    value +
                                      (e.key === "ArrowLeft" ? -delta : delta),
                                  ),
                                ),
                        );
                      }
                    }}
                    style={{ left: `${split}%` }}
                  >
                    <span>↔</span>
                  </div>
                </>
              )}
            </div>
          )}
        </div>
        {original && !heat && (
          <>
            <span className="image-label original">
              {replacedSource ? "压缩后" : "原图"}
            </span>
            {result && <span className="image-label compressed">压缩后</span>}
          </>
        )}
      </div>
      <div className="preview-footer">
        <span>
          {(() => {
            const hint = originalHint(task);
            return (
              <>
                {task.bitDepth === 16 &&
                task.outputBitDepth != null &&
                task.outputBitDepth !== 16
                  ? "已转为 8 位 · "
                  : ""}
                {task.outcome
                  ? outcomeNames[task.outcome] || task.outcome
                  : "原始文件"}
                {hint ? ` · ${hint.detail}` : " · 放大后可滚动查看细节"}
              </>
            );
          })()}
        </span>
        <button className="button" onClick={onClose}>
          完成
        </button>
      </div>
    </dialog>
  );
}
