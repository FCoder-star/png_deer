import { invoke } from "@tauri-apps/api/core";
import type { PreviewPayload } from "./types";

const cache = new Map<string, Blob>();
export async function previewData(
  args: { id: string; output: boolean; maxSide?: number; full?: boolean },
  key?: string,
): Promise<PreviewPayload> {
  let blob = key ? cache.get(key) : undefined;
  if (!blob) {
    const buffer = await invoke<ArrayBuffer>("preview_image", args);
    blob = new Blob([buffer], { type: "image/png" });
  }
  if (key) {
    cache.delete(key);
    cache.set(key, blob);
    if (cache.size > 128) cache.delete(cache.keys().next().value!);
  }
  const header = new DataView(await blob.slice(0, 24).arrayBuffer());
  return {
    width: header.getUint32(16),
    height: header.getUint32(20),
    dataUrl: URL.createObjectURL(blob),
  };
}
