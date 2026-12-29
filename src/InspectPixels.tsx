import { useEffect, useRef } from "react";
import type { PreviewPayload } from "./types";

export default function InspectPixels({
  original,
  result,
  heat,
  lens,
  split,
}: {
  original: PreviewPayload;
  result: PreviewPayload | null;
  heat: boolean;
  lens: boolean;
  split: number;
}) {
  const ref = useRef<HTMLCanvasElement>(null);
  const magnifier = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const canvas = ref.current;
    if (!canvas || !heat || !result) return;
    let active = true;
    const a = new Image(),
      b = new Image();
    a.src = original.dataUrl;
    b.src = result.dataUrl;
    const scale = Math.min(1, 1536 / Math.max(original.width, original.height));
    const w = (canvas.width = Math.max(1, Math.round(original.width * scale)));
    const h = (canvas.height = Math.max(
      1,
      Math.round(original.height * scale),
    ));
    const ctx = canvas.getContext("2d", { willReadFrequently: true });
    if (!ctx) return;
    void Promise.all([a.decode(), b.decode()])
      .then(() => {
        if (!active) return;
        const read = (image: HTMLImageElement) => {
          ctx.clearRect(0, 0, w, h);
          ctx.drawImage(image, 0, 0, w, h);
          return ctx.getImageData(0, 0, w, h);
        };
        const diff = read(a),
          pixels = diff.data,
          other = read(b).data;
        for (let i = 0; i < pixels.length; i += 4) {
          let d = 0;
          for (let j = i; j < i + 4; j++)
            d = Math.max(d, Math.abs(pixels[j] - other[j]));
          pixels[i] = d * 12;
          pixels[i + 1] = Math.max(0, d - 20) * 5;
          pixels[i + 2] = 0;
          pixels[i + 3] = 255;
        }
        ctx.putImageData(diff, 0, 0);
      })
      .catch(() => {
        if (active) {
          ctx.fillStyle = "red";
          ctx.fillText("无法计算差异", 10, 20);
        }
      });
    return () => {
      active = false;
    };
  }, [heat, original, result]);
  useEffect(() => {
    const canvas = magnifier.current,
      parent = canvas?.parentElement;
    if (!lens || !canvas || !parent) return;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    const move = (e: PointerEvent) => {
      const bounds = parent.getBoundingClientRect();
      const x = e.clientX - bounds.left,
        y = e.clientY - bounds.top;
      const k = Math.min(
        bounds.width / original.width,
        bounds.height / original.height,
      );
      const w = original.width * k,
        h = original.height * k;
      const dx = (bounds.width - w) / 2,
        dy = (bounds.height - h) / 2;
      const image =
        heat && result
          ? ref.current
          : parent.querySelector<HTMLImageElement>(
              result && x > (bounds.width * split) / 100
                ? ".result-image"
                : "img",
            );
      if (!image) return;
      ctx.clearRect(0, 0, 144, 144);
      ctx.imageSmoothingEnabled = false;
      ctx.drawImage(image, 72 + (dx - x) * 3, 72 + (dy - y) * 3, w * 3, h * 3);
      canvas.style.display = "block";
      canvas.style.left = x - 72 + "px";
      canvas.style.top = y - 72 + "px";
    };
    const leave = () => {
      canvas.style.display = "none";
    };
    parent.addEventListener("pointermove", move);
    parent.addEventListener("pointerleave", leave);
    return () => {
      leave();
      parent.removeEventListener("pointermove", move);
      parent.removeEventListener("pointerleave", leave);
    };
  }, [lens, heat, original, result, split]);
  return (
    <>
      {heat && result && (
        <canvas
          aria-label="差异热力图，越亮差异越大"
          className="heat-map"
          ref={ref}
        />
      )}
      {lens && (
        <canvas
          width="144"
          height="144"
          className="magnifier"
          ref={magnifier}
        />
      )}
    </>
  );
}
