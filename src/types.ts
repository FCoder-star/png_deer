export interface Settings {
  mode: "smart" | "custom" | "lossless" | "small";
  speed: "smart" | "fast" | "fine" | "lossless";
  sizeKb: number | null;
  backup: boolean;
  target: number | null;
  fineSearch: boolean;
  recursive: boolean;
  allow16Bit: boolean;
  outputDir: string | null;
  outputMode: "directory" | "overwrite" | "suffix";
  preserveStructure: boolean;
  suffix: string;
  jpeg: { quality: number };
  webp: { mode: "preserve" | "lossless" | "lossy"; quality: number };
}
export type ImageFormat = "png" | "jpeg" | "webp";
export const formatNames: Record<ImageFormat, string> = {
  png: "PNG",
  jpeg: "JPEG",
  webp: "WebP",
};
export interface Task {
  fingerprint: string;
  id: string;
  path: string;
  name: string;
  sourceRoot: string | null;
  relativePath: string | null;
  bytes: number;
  width: number;
  height: number;
  format: ImageFormat | null;
  displayWidth: number;
  displayHeight: number;
  hasAlpha: boolean;
  webpEncoding: "lossy" | "lossless" | null;
  bitDepth: number;
  modifiedMs: number;
  status: "waiting" | "processing" | "completed" | "failed" | "skipped";
  error: string | null;
  outputPath: string | null;
  outputBytes: number | null;
  outputBitDepth: number | null;
  strategy?: string | null;
  outcome: string | null;
  elapsedMs: number | null;
}
export interface Snapshot {
  tasks: Task[];
  running: boolean;
  paused?: boolean;
  stopping: boolean;
  scanning: boolean;
  revision: number;
  settings: Settings;
}
export interface PreviewPayload {
  dataUrl: string;
  width: number;
  height: number;
}
export interface ImportReport {
  discovered: number;
  added: number;
  duplicates: number;
  updated: number;
  unsupported: number;
  excluded: number;
  unreadable: number;
  cancelled: boolean;
  issues: Array<{ path: string; code: string; message: string }>;
  omittedIssues: number;
}
export interface ImportResult {
  snapshot: Snapshot;
  report: ImportReport;
}
export const defaults: Settings = {
  mode: "smart",
  speed: "smart",
  sizeKb: null,
  backup: false,
  target: null,
  fineSearch: false,
  recursive: true,
  allow16Bit: false,
  outputDir: null,
  outputMode: "suffix",
  preserveStructure: true,
  suffix: "_compressed",
  jpeg: { quality: 85 },
  webp: { mode: "preserve", quality: 80 },
};
export function normalizeSettings(settings: Partial<Settings>): Settings {
  const mode =
    settings.outputMode ??
    (settings.outputDir
      ? "directory"
      : settings.suffix === ""
        ? "overwrite"
        : "suffix");
  return {
    ...defaults,
    ...settings,
    outputMode: mode,
    outputDir: mode === "directory" ? (settings.outputDir ?? null) : null,
    suffix: mode === "suffix" ? settings.suffix || "_compressed" : "",
    jpeg: { ...defaults.jpeg, ...settings.jpeg },
    webp: { ...defaults.webp, ...settings.webp },
  };
}
export function validateSettings(settings: Settings): string | null {
  if (
    settings.sizeKb !== null &&
    (!Number.isInteger(settings.sizeKb) ||
      settings.sizeKb < 1 ||
      settings.sizeKb > 131072)
  )
    return "目标大小须为 1–131072 KB 的整数";
  if (settings.outputMode === "directory" && !settings.outputDir)
    return "请选择输出目录，不能使用任意图片的源目录。";
  if (settings.outputMode === "suffix" && !settings.suffix.trim())
    return "保存到原目录时请填写后缀，或选择直接覆盖原图。";
  if (
    settings.target !== null &&
    (!Number.isFinite(settings.target) ||
      settings.target < 0 ||
      settings.target > 100)
  )
    return "PNG 感知质量目标请输入 0–100 之间的有限数值。";
  if (
    !Number.isInteger(settings.jpeg.quality) ||
    settings.jpeg.quality < 1 ||
    settings.jpeg.quality > 100
  )
    return "JPEG 编码质量请输入 1–100 之间的整数。";
  if (
    !Number.isInteger(settings.webp.quality) ||
    settings.webp.quality < 0 ||
    settings.webp.quality > 100
  )
    return "WebP 编码质量请输入 0–100 之间的整数。";
  if (!["preserve", "lossless", "lossy"].includes(settings.webp.mode))
    return "请选择有效的 WebP 压缩方式。";
  if (
    /[<>:"/\\|?*\x00-\x1f]/.test(settings.suffix) ||
    /[ .]$/.test(settings.suffix) ||
    new TextEncoder().encode(settings.suffix).length > 64
  )
    return "文件名后缀不能包含非法字符或以空格、点结尾，最长 64 字节。";
  return null;
}
export function importSummary(report: ImportReport): string {
  const parts = [
    report.cancelled
      ? `扫描已取消，已加入 ${report.added} 张`
      : `已加入 ${report.added} 张图片`,
  ];
  if (report.updated) parts.push(`更新 ${report.updated} 张已变化图片`);
  if (report.duplicates) parts.push(`${report.duplicates} 张已在队列中`);
  if (report.unsupported) parts.push(`${report.unsupported} 个文件格式不支持`);
  if (report.excluded) parts.push(`排除 ${report.excluded} 项`);
  if (report.unreadable) parts.push(`${report.unreadable} 项无法读取`);
  if (
    !report.added &&
    !report.updated &&
    !report.cancelled &&
    !report.duplicates &&
    !report.unsupported &&
    !report.excluded &&
    !report.unreadable
  )
    parts.push("未找到 PNG、JPG/JPEG 或 WebP 图片，请检查目录与子文件夹设置");
  return parts.join(" · ");
}
export const emptySnapshot: Snapshot = {
  tasks: [],
  running: false,
  stopping: false,
  scanning: false,
  revision: 0,
  settings: defaults,
};
export function bytes(n: number): string {
  if (n < 1024) return `${n} B`;
  if (n < 1024 ** 2) return `${(n / 1024).toFixed(1)} KB`;
  return `${(n / 1024 ** 2).toFixed(2)} MB`;
}
export const outcomeNames: Record<string, string> = {
  hit: "压缩完成",
  miss: "未达到质量目标",
  exact: "无损调色板",
  lossless: "无损优化",
  original: "无需压缩",
  lossy: "压缩完成",
  compressed: "压缩完成",
};
export const statusNames: Record<Task["status"], string> = {
  waiting: "等待处理",
  processing: "正在压缩",
  completed: "已完成",
  failed: "处理失败",
  skipped: "已跳过",
};
