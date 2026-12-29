import { useState } from "react";
import Icon from "./Icon";
import { formatNames } from "./types";
import type { ImageFormat, Settings } from "./types";

export default function FormatSettings({
  settings,
  onChange,
  targetText,
  onTargetTextChange,
}: {
  settings: Settings;
  onChange: (settings: Settings) => void;
  targetText: string;
  onTargetTextChange: (text: string) => void;
}) {
  const [format, setFormat] = useState<ImageFormat>("png");
  return (
    <section className="setting-section format-settings">
      <div className="format-tabs" role="group" aria-label="按格式设置压缩参数">
        {(["png", "jpeg", "webp"] as const).map((value) => (
          <button
            key={value}
            aria-pressed={format === value}
            className={format === value ? "active" : ""}
            onClick={() => setFormat(value)}
          >
            {formatNames[value]}
          </button>
        ))}
      </div>
      {format === "png" ? (
        <>
          <label className="extra-option">
            PNG 策略
            <select
              value={settings.fineSearch ? "fine" : settings.speed}
              onChange={(e) =>
                onChange({
                  ...settings,
                  speed: e.target.value as Settings["speed"],
                  target:
                    e.target.value === "lossless" ? null : settings.target,
                  fineSearch: false,
                })
              }
            >
              <option value="fast">极速</option>
              <option value="smart">智能</option>
              <option value="fine">精细</option>
              <option value="lossless">无损</option>
            </select>
          </label>
          {settings.speed === "lossless" ? (
            <small>保留像素，可能移除非色彩元数据。</small>
          ) : (
            <>
              <div className="mode-selector">
                <button
                  className={settings.target === null ? "active" : ""}
                  onClick={() => onChange({ ...settings, target: null })}
                >
                  <Icon name="leaf" size={17} />
                  自动质量
                </button>
                <button
                  className={settings.target !== null ? "active" : ""}
                  onClick={() =>
                    onChange({
                      ...settings,
                      target: targetText.trim() ? Number(targetText) : NaN,
                    })
                  }
                >
                  <Icon name="settings" size={17} />
                  指定目标
                </button>
              </div>
              {settings.target !== null && (
                <label className="input-label">
                  感知质量目标（非百分比）
                  <input
                    type="number"
                    min="0"
                    max="100"
                    step="1"
                    value={targetText}
                    onChange={(e) => {
                      onTargetTextChange(e.target.value);
                      onChange({
                        ...settings,
                        target: e.target.value.trim()
                          ? Number(e.target.value)
                          : NaN,
                      });
                    }}
                  />
                </label>
              )}
            </>
          )}
          <label
            className="check-row png-depth-option"
            title="转为 8 位可能损失颜色精度。"
          >
            <input
              type="checkbox"
              checked={settings.allow16Bit}
              onChange={(e) =>
                onChange({ ...settings, allow16Bit: e.target.checked })
              }
            />
            允许 16 位转为 8 位<span className="depth-note">可能损失精度</span>
          </label>
        </>
      ) : format === "jpeg" ? (
        <>
          <label className="input-label">
            编码质量（1–100）
            <input
              type="number"
              min="1"
              max="100"
              step="1"
              value={
                Number.isFinite(settings.jpeg.quality)
                  ? settings.jpeg.quality
                  : ""
              }
              onChange={(e) =>
                onChange({
                  ...settings,
                  jpeg: { quality: e.target.valueAsNumber },
                })
              }
            />
          </label>
          <p className="setting-help">
            数值越高，通常画质越好、文件越大。100 也不代表无损。
          </p>
        </>
      ) : (
        <>
          <label className="input-label webp-mode">
            压缩方式
            <select
              value={settings.webp.mode}
              onChange={(e) =>
                onChange({
                  ...settings,
                  webp: {
                    ...settings.webp,
                    mode: e.target.value as Settings["webp"]["mode"],
                  },
                })
              }
            >
              <option value="preserve">跟随原图</option>
              <option value="lossless">无损压缩</option>
              <option value="lossy">有损压缩</option>
            </select>
          </label>
          {settings.webp.mode !== "lossless" && (
            <label className="input-label">
              有损编码质量（0–100）
              <input
                type="number"
                min="0"
                max="100"
                step="1"
                value={
                  Number.isFinite(settings.webp.quality)
                    ? settings.webp.quality
                    : ""
                }
                onChange={(e) =>
                  onChange({
                    ...settings,
                    webp: { ...settings.webp, quality: e.target.valueAsNumber },
                  })
                }
              />
            </label>
          )}
          <p className="setting-help">
            {settings.webp.mode === "preserve"
              ? "原图无损则保持无损；有损原图使用上方质量。"
              : settings.webp.mode === "lossless"
                ? "保留解码后的像素，不恢复原图已丢失的细节。"
                : "透明度保持不变；质量 100 也不代表无损。"}
          </p>
        </>
      )}
    </section>
  );
}
