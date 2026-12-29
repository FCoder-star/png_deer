import { useEffect, useRef, useState } from "react";
import { isTauri } from "@tauri-apps/api/core";
import Icon from "./Icon";
import { previewData } from "./previewData";
import type { Task } from "./types";

// Queue small previews one at a time, dropping work when rows leave the viewport.
let pending = Promise.resolve();
export default function Thumbnail({ task }: { task: Task }) {
  const element = useRef<HTMLSpanElement>(null);
  const [source, setSource] = useState("");
  const [failed, setFailed] = useState(false);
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
      pending = pending.then(async () => {
        queued = false;
        if (!active || !visible) return;
        try {
          const data = await previewData(
            {
              id: task.id,
              output: task.path === task.outputPath,
              maxSide: 96,
            },
            JSON.stringify([
              task.id,
              task.fingerprint,
              task.outputPath,
              task.elapsedMs,
            ]),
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
  }, [task.id, task.width, task.fingerprint, task.outputPath === task.path]);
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
