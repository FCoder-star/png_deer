import { invoke } from "@tauri-apps/api/core";
import type { PreviewPayload } from "./types";

interface CacheEntry {
  blob: Blob;
  width: number;
  height: number;
  bytes: number;
}

const THUMB_MAX_ENTRIES = 128;
const LARGE_MAX_ENTRIES = 6;
const LARGE_MAX_BYTES = 32 * 1024 * 1024;

const thumbCache = new Map<string, CacheEntry>();
const largeCache = new Map<string, CacheEntry>();
let largeBytes = 0;

function getCached(cache: Map<string, CacheEntry>, key: string) {
  const entry = cache.get(key);
  if (entry) {
    cache.delete(key);
    cache.set(key, entry);
  }
  return entry;
}

function setLargeCached(key: string, entry: CacheEntry) {
  const existing = largeCache.get(key);
  if (existing) {
    largeBytes -= existing.bytes;
    largeCache.delete(key);
  }
  if (entry.bytes > LARGE_MAX_BYTES) return;
  largeCache.set(key, entry);
  largeBytes += entry.bytes;
  while (largeCache.size > LARGE_MAX_ENTRIES || largeBytes > LARGE_MAX_BYTES) {
    const oldestKey = largeCache.keys().next().value;
    if (oldestKey === undefined) break;
    const oldest = largeCache.get(oldestKey)!;
    largeBytes -= oldest.bytes;
    largeCache.delete(oldestKey);
  }
}

export async function previewData(
  args: { id: string; output: boolean; maxSide?: number; full?: boolean },
  key?: string,
): Promise<PreviewPayload> {
  const isThumb = !args.full && args.maxSide != null && args.maxSide <= 256;
  const cache = isThumb ? thumbCache : largeCache;
  let entry = key ? getCached(cache, key) : undefined;
  if (!entry) {
    const buffer = await invoke<ArrayBuffer>("preview_image", args);
    const header = new DataView(buffer, 0, 24);
    const blob = new Blob([buffer], { type: "image/png" });
    entry = {
      blob,
      width: header.getUint32(16),
      height: header.getUint32(20),
      bytes: buffer.byteLength,
    };
    if (key) {
      if (isThumb) {
        thumbCache.delete(key);
        thumbCache.set(key, entry);
        if (thumbCache.size > THUMB_MAX_ENTRIES) {
          thumbCache.delete(thumbCache.keys().next().value!);
        }
      } else {
        setLargeCached(key, entry);
      }
    }
  }
  return {
    width: entry.width,
    height: entry.height,
    dataUrl: URL.createObjectURL(entry.blob),
  };
}
