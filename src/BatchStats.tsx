import { useState, useEffect } from "react";
export default function BatchStats({
  finished,
  total,
}: {
  finished: number;
  total: number;
}) {
  const [base] = useState(() => ({ time: Date.now(), finished }));
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, []);
  const speed = ((finished - base.finished) * 1000) / (now - base.time);
  return now > base.time && speed > 0 ? (
    <span>
      {speed.toFixed(1)} 张/秒 · 约剩 {Math.ceil((total - finished) / speed)} 秒
    </span>
  ) : null;
}
