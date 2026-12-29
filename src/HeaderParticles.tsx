import { useEffect, useRef } from "react";

type Particle = {
  x: number;
  y: number;
  speed: number;
  alpha: number;
  radius: number;
  angle: number;
  spin: number;
};

/** Mouse trails with steady falling motion, confined to the header. */
export default function HeaderParticles() {
  const containerRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    const container = containerRef.current;
    const canvas = canvasRef.current;
    if (!container || !canvas) return;
    const context = canvas.getContext("2d");
    if (!context) return;

    const reducedMotion = window.matchMedia("(prefers-reduced-motion: reduce)");
    let particles: Particle[] = [];
    let mouse: { x: number; y: number } | null = null;
    let width = 0;
    let height = 0;
    let visible = true;
    let frame = 0;
    let previousTime = 0;
    let emission = 0;
    let pixelRatio = 1;

    function reset() {
      cancelAnimationFrame(frame);
      frame = 0;
      previousTime = 0;
      emission = 0;
      mouse = null;
      particles = [];
      context!.clearRect(0, 0, width, height);
    }

    function resize() {
      reset();
      const bounds = container!.getBoundingClientRect();
      width = bounds.width;
      height = bounds.height;
      pixelRatio = window.devicePixelRatio || 1;
      canvas!.width = Math.round(width * pixelRatio);
      canvas!.height = Math.round(height * pixelRatio);
      context!.setTransform(pixelRatio, 0, 0, pixelRatio, 0, 0);
    }

    function draw(time: number) {
      frame = 0;
      if (reducedMotion.matches || document.hidden || !visible) {
        reset();
        return;
      }
      // Keep the sparse emission rate consistent on both 60 Hz and 120 Hz displays.
      const elapsed = previousTime
        ? Math.min((time - previousTime) / 1000, 0.05)
        : 1 / 60;
      previousTime = time;
      if (mouse) {
        emission += elapsed * 28;
        const count = Math.floor(emission);
        emission -= count;
        for (let i = 0; i < count && particles.length < 100; i++) {
          particles.push({
            x: mouse.x + (Math.random() - 0.5) * 20,
            y: mouse.y + (Math.random() - 0.5) * 8,
            speed: 60 + Math.random() * 120,
            alpha: 0.2 + Math.random() * 0.25,
            radius: 3.5 + Math.random() * 2,
            angle: Math.random() * Math.PI * 2,
            spin: (Math.random() - 0.5) * 1.2,
          });
        }
      }
      context!.clearRect(0, 0, width, height);
      particles = particles.filter((particle) => {
        particle.y += particle.speed * elapsed;
        particle.angle += particle.spin * elapsed;
        if (particle.y > height + particle.radius) return false;
        const fade = Math.min(1, Math.max(0, (height - particle.y) / 16));
        context!.globalAlpha = particle.alpha * fade;

        // A soft halo behind a six-armed crystal, visible against the ivory header.
        const haloRadius = particle.radius * 2.2;
        const halo = context!.createRadialGradient(
          particle.x,
          particle.y,
          0,
          particle.x,
          particle.y,
          haloRadius,
        );
        halo.addColorStop(0, "rgba(13, 148, 136, 0.55)");
        halo.addColorStop(0.35, "rgba(13, 148, 136, 0.22)");
        halo.addColorStop(1, "rgba(13, 148, 136, 0)");
        context!.fillStyle = halo;
        context!.fillRect(
          particle.x - haloRadius,
          particle.y - haloRadius,
          haloRadius * 2,
          haloRadius * 2,
        );
        context!.save();
        context!.translate(particle.x, particle.y);
        context!.rotate(particle.angle);
        context!.strokeStyle = "#0d9488";
        context!.lineWidth = 0.85;
        context!.lineCap = "round";
        context!.lineJoin = "round";
        context!.beginPath();
        for (let arm = 0; arm < 6; arm++) {
          const angle = (arm * Math.PI) / 3;
          const cos = Math.cos(angle);
          const sin = Math.sin(angle);
          const radius = particle.radius;
          context!.moveTo(0, 0);
          context!.lineTo(cos * radius, sin * radius);
          const branch = radius * 0.58;
          for (const side of [-1, 1]) {
            const tipAngle = angle + (side * Math.PI) / 3;
            context!.moveTo(cos * branch, sin * branch);
            context!.lineTo(
              cos * branch + Math.cos(tipAngle) * radius * 0.32,
              sin * branch + Math.sin(tipAngle) * radius * 0.32,
            );
          }
        }
        context!.stroke();
        context!.restore();
        return true;
      });
      context!.globalAlpha = 1;
      if (mouse || particles.length) frame = requestAnimationFrame(draw);
      else previousTime = 0;
    }

    function move(event: PointerEvent) {
      if (
        event.pointerType === "touch" ||
        reducedMotion.matches ||
        document.hidden ||
        !visible
      )
        return;
      if (pixelRatio !== window.devicePixelRatio) resize();
      const bounds = container!.getBoundingClientRect();
      mouse = { x: event.clientX - bounds.left, y: event.clientY - bounds.top };
      if (!frame && width && height) frame = requestAnimationFrame(draw);
    }
    function leave() {
      mouse = null;
      emission = 0;
    }

    const resizeObserver = new ResizeObserver(resize);
    const intersectionObserver = new IntersectionObserver(([entry]) => {
      visible = entry.isIntersecting;
      if (!visible) reset();
    });
    resize();
    resizeObserver.observe(container);
    intersectionObserver.observe(container);
    container.addEventListener("pointermove", move);
    container.addEventListener("pointerleave", leave);
    container.addEventListener("pointercancel", leave);
    window.addEventListener("blur", reset);
    document.addEventListener("visibilitychange", reset);
    reducedMotion.addEventListener("change", reset);
    return () => {
      reset();
      resizeObserver.disconnect();
      intersectionObserver.disconnect();
      container.removeEventListener("pointermove", move);
      container.removeEventListener("pointerleave", leave);
      container.removeEventListener("pointercancel", leave);
      window.removeEventListener("blur", reset);
      document.removeEventListener("visibilitychange", reset);
      reducedMotion.removeEventListener("change", reset);
    };
  }, []);

  return (
    <div ref={containerRef} className="header-particles" aria-hidden="true">
      <canvas ref={canvasRef} />
    </div>
  );
}
