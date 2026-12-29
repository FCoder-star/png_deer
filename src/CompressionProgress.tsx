export default function CompressionProgress({
  finished,
  total,
  paused,
  stopping,
}: {
  finished: number;
  total: number;
  paused?: boolean;
  stopping: boolean;
}) {
  const percent = total
    ? Math.min(100, Math.round((finished / total) * 100))
    : 0;
  return (
    <div className={`compression-energy ${stopping ? "is-stopping" : ""}`}>
      <div className="energy-orbit" aria-hidden="true">
        <span />
        <span />
        <i>↓</i>
      </div>
      <div className="energy-content">
        <div className="energy-caption">
          <span>
            {stopping
              ? "正在完成已启动任务"
              : paused
                ? "已暂停派发"
                : "正在压缩"}
            <b className="energy-dots" aria-hidden="true">
              ···
            </b>
          </span>
          <span>
            <strong>{percent}%</strong>
            <small>
              {finished} / {total} 张已处理
            </small>
          </span>
        </div>
        <div
          className="energy-track"
          role="progressbar"
          aria-label="图片处理进度"
          aria-valuemin={0}
          aria-valuemax={total || 1}
          aria-valuenow={finished}
          aria-valuetext={`${finished} / ${total} 张已处理`}
        >
          <div className="energy-fill" style={{ width: `${percent}%` }} />
          <div className="energy-particles" aria-hidden="true">
            <i />
            <i />
            <i />
          </div>
          <span
            className="energy-tip"
            style={{ left: `${percent}%` }}
            aria-hidden="true"
          />
        </div>
      </div>
    </div>
  );
}
