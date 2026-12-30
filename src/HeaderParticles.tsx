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
    let boundsLeft = 0;
    let boundsTop = 0;
    let visible = true;
    let frame = 0;
    let previousTime = 0;
    let emission = 0;
    let pixelRatio = 1;

    // Pre-render one canonical crystal + halo sprite to avoid creating hundreds of
    // RadialGradients and stroking 18 path segments per particle on every frame.
    const SPRITE_RADIUS = 8;
    const SPRITE_HALO = SPRITE_RADIUS * 2.2;
    const SPRITE_HALF = Math.ceil(SPRITE_HALO) + 2;
    const SPRITE_SIZE = SPRITE_HALF * 2;
    const sprite = document.createElement("canvas");
    const spriteCtx = sprite.getContext("2d");

    function buildSprite(dpr: number) {
      if (!spriteCtx) return;
      sprite.width = Math.round(SPRITE_SIZE * dpr);
      sprite.height = Math.round(SPRITE_SIZE * dpr);
      spriteCtx.setTransform(dpr, 0, 0, dpr, 0, 0);
      spriteCtx.clearRect(0, 0, SPRITE_SIZE, SPRITE_SIZE);
      const cx = SPRITE_HALF;
      const cy = SPRITE_HALF;
      const halo = spriteCtx.createRadialGradient(cx, cy, 0, cx, cy, SPRITE_HALO);
      halo.addColorStop(0, "rgba(105, 86, 207, 0.55)");
      halo.addColorStop(0.35, "rgba(105, 86, 207, 0.22)");
      halo.addColorStop(1, "rgba(105, 86, 207, 0)");
      spriteCtx.fillStyle = halo;
      spriteCtx.fillRect(0, 0, SPRITE_SIZE, SPRITE_SIZE);
      spriteCtx.strokeStyle = "#6956cf";
      spriteCtx.lineWidth = 0.85 * (SPRITE_RADIUS / 4.5);
      spriteCtx.lineCap = "round";
      spriteCtx.lineJoin = "round";
      spriteCtx.beginPath();
      for (let arm = 0; arm < 6; arm++) {
        const angle = (arm * Math.PI) / 3;
        const cos = Math.cos(angle);
        const sin = Math.sin(angle);
        spriteCtx.moveTo(cx, cy);
        spriteCtx.lineTo(cx + cos * SPRITE_RADIUS, cy + sin * SPRITE_RADIUS);
        const branch = SPRITE_RADIUS * 0.58;
        for (const side of [-1, 1]) {
          const tipAngle = angle + (side * Math.PI) / 3;
          spriteCtx.moveTo(cx + cos * branch, cy + sin * branch);
          spriteCtx.lineTo(
            cx + cos * branch + Math.cos(tipAngle) * SPRITE_RADIUS * 0.32,
            cy + sin * branch + Math.sin(tipAngle) * SPRITE_RADIUS * 0.32,
          );
        }
      }
      spriteCtx.stroke();
    }

    function reset() {
      cancelAnimationFrame(frame);
      frame = 0;
      previousTime = 0;
      emission = 0;
      mouse = null;
      particles = [];
      context!.clearRect(0, 0, width, height);
    }

    function updateBounds() {
      const bounds = container!.getBoundingClientRect();
      boundsLeft = bounds.left;
      boundsTop = bounds.top;
      return bounds;
    }

    function resize() {
      reset();
      const bounds = updateBounds();
      width = bounds.width;
      height = bounds.height;
      pixelRatio = window.devicePixelRatio || 1;
      canvas!.width = Math.round(width * pixelRatio);
      canvas!.height = Math.round(height * pixelRatio);
      context!.setTransform(pixelRatio, 0, 0, pixelRatio, 0, 0);
      buildSprite(pixelRatio);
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
      let write = 0;
      for (let i = 0; i < particles.length; i++) {
        const particle = particles[i];
        particle.y += particle.speed * elapsed;
        particle.angle += particle.spin * elapsed;
        if (particle.y > height + particle.radius) continue;
        particles[write++] = particle;
        const fade = Math.min(1, Math.max(0, (height - particle.y) / 16));
        const scale = particle.radius / SPRITE_RADIUS;
        const drawHalf = SPRITE_HALF * scale;
        context!.globalAlpha = particle.alpha * fade;
        const cos = Math.cos(particle.angle) * pixelRatio;
        const sin = Math.sin(particle.angle) * pixelRatio;
        context!.setTransform(
          cos,
          sin,
          -sin,
          cos,
          particle.x * pixelRatio,
          particle.y * pixelRatio,
        );
        context!.drawImage(sprite, -drawHalf, -drawHalf, drawHalf * 2, drawHalf * 2);
      }
      particles.length = write;
      context!.setTransform(pixelRatio, 0, 0, pixelRatio, 0, 0);
      context!.globalAlpha = 1;
      if (mouse || particles.length) frame = requestAnimationFrame(draw);
      else previousTime = 0;
    }

    function enter() {
      updateBounds();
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
      mouse = { x: event.clientX - boundsLeft, y: event.clientY - boundsTop };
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
    container.addEventListener("pointerenter", enter);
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
      container.removeEventListener("pointerenter", enter);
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
