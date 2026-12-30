import { useEffect, useRef, useState } from "react";
import { isTauri } from "@tauri-apps/api/core";
import Icon from "./Icon";
import { previewData } from "./previewData";
import type { Task } from "./types";

// Bound concurrent thumbnail requests to match backend preview concurrency, dropping offscreen work.
const MAX_THUMB_CONCURRENCY = 2;
let activeThumbs = 0;
const thumbQueue: Array<() => Promise<void>> = [];

function scheduleThumb(job: () => Promise<void>) {
  thumbQueue.push(job);
  drainThumbs();
}

function drainThumbs() {
  while (activeThumbs < MAX_THUMB_CONCURRENCY && thumbQueue.length > 0) {
    const next = thumbQueue.shift()!;
    activeThumbs += 1;
    void next().finally(() => {
      activeThumbs -= 1;
      drainThumbs();
    });
  }
}

export default function Thumbnail({ task }: { task: Task }) {
  const element = useRef<HTMLSpanElement>(null);
  const [source, setSource] = useState("");
  const [failed, setFailed] = useState(false);
  const replacedSource = task.path === task.outputPath;
  useEffect(() => {
    if (!isTauri() || !task.width || !element.current) return;
    let active = true,
      url = "";
    setSource("");
    setFailed(false);
    let visible = false;
    let queued = false;
    let loaded = false;
    const observer = new IntersectionObserver(([entry]) => {
      visible = entry.isIntersecting;
      if (!visible || queued || loaded) return;
      queued = true;
      scheduleThumb(async () => {
        queued = false;
        if (!active || !visible) return;
        try {
          const cacheKey = replacedSource
            ? JSON.stringify(["thumb", task.id, "out", task.outputPath, task.outputBytes])
            : JSON.stringify(["thumb", task.id, "src", task.fingerprint]);
          const data = await previewData(
            {
              id: task.id,
              output: replacedSource,
              maxSide: 96,
            },
            cacheKey,
          );
          if (!active) {
            URL.revokeObjectURL(data.dataUrl);
            return;
          }
          url = data.dataUrl;
          if (active) {
            loaded = true;
            setSource(data.dataUrl);
            observer.disconnect();
          }
        } catch {
          if (active) {
            setFailed(true);
            observer.disconnect();
          }
        }
      });
    });
    observer.observe(element.current);
    return () => {
      active = false;
      URL.revokeObjectURL(url);
      observer.disconnect();
    };
  }, [task.id, task.width, task.fingerprint, replacedSource, replacedSource ? task.outputBytes : null]);
  return (
    <span
      ref={element}
      className="file-thumbnail"
      title={failed ? "缩略图无法读取，点击重试大图预览" : "点击预览图片"}
    >
      {source && !failed ? (
        <img
          src={source}
          alt=""
          draggable={false}
          onError={() => setFailed(true)}
        />
      ) : (
        <Icon name="image" size={22} />
      )}
    </span>
  );
}
