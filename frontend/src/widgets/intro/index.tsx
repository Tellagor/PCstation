import styles from "./Intro.module.css";
import Emblem from "@/shared/assets/icons/emblem.svg";
import { el, type TvState } from "@/shared/bridge";
export function Intro() {
  return (
    <div id="intro" className={styles.intro} hidden aria-label="PCstation">
      <canvas></canvas>
      <div className={styles.signature}>
        <Emblem className={styles.emblem} />
        <div className={styles.wordmark}>PCstation</div>
      </div>
    </div>
  );
}
// The TV webview survives closing and reopening the launcher.
export function createIntro() {
  const root = el("intro");
  const library = el("launcher");
  const canvas = root.querySelector("canvas")!;
  const mark = root.querySelector<HTMLElement>(`.` + styles.emblem)!;
  const label = root.querySelector<HTMLElement>(`.` + styles.wordmark)!;
  const sweep = el("sweep");
  const ctx = canvas.getContext("2d")!;
  const duration = 2850;
  let seen = 0,
    frame = 0,
    timeout = 0;
  const smooth = (value: number) => {
    const x = Math.min(1, Math.max(0, value));
    return x * x * (3 - 2 * x);
  };

  // Each sheet has a thin reflective lip and a wider translucent interior.
  function sheet(time: number, side: number, color: string, depth: number) {
    const drift = Math.sin(time * 1.35 + depth * 3);
    const y = 520 + 80 * drift + depth * 125;
    const crest = 185 + 180 * Math.sin(time + depth);
    ctx.save();
    if (side < 0) {
      ctx.translate(1600, 900);
      ctx.rotate(Math.PI);
    }
    const curve = new Path2D();
    curve.moveTo(-50, y);
    const join = 690 + drift * 80;
    const reach = 400 - time * 70;
    curve.bezierCurveTo(420, y - crest, 1000 - reach, join + 265, 1000, join);
    curve.bezierCurveTo(
      1000 + reach,
      join - 265,
      1400,
      560 - crest,
      1660,
      535 - crest,
    );
    const glass = new Path2D(curve);
    glass.lineTo(1660, 1000);
    glass.lineTo(-50, 1000);
    glass.closePath();
    const light = ctx.createLinearGradient(0, 0, 1600, 0);
    const center = 0.14 + 0.68 * smooth((time - 0.12 - depth * 0.4) / 2.3);
    light.addColorStop(0, color + "18");
    light.addColorStop(center - 0.11, color + "37");
    light.addColorStop(center, "#d7faffbc");
    light.addColorStop(center + 0.11, color + "65");
    light.addColorStop(1, color + "24");
    ctx.strokeStyle = light;
    ctx.lineWidth = 1.6;
    ctx.stroke(curve);
    ctx.clip(glass);
    for (let i = 1; i <= 12; i++) {
      ctx.globalAlpha = 0.15 / (1 + i * 0.7);
      ctx.lineWidth = 2 + i * i * 1.6;
      ctx.stroke(curve);
    }
    ctx.restore();
  }

  function draw(ms: number) {
    const t = ms / 1000;
    const reveal = smooth((ms - 140) / 1150);
    const exit = smooth((ms - 2220) / 630);
    const glow = ctx.createRadialGradient(800, 390, 0, 800, 400, 900);
    glow.addColorStop(0, "#213e72");
    glow.addColorStop(0.4, "#0b1936");
    glow.addColorStop(1, "#01030a");
    ctx.fillStyle = glow;
    ctx.fillRect(0, 0, 1600, 900);
    sheet(t, 1, "#57caff", 0);
    sheet(t, -1, "#9798ff", 0.4);
    sheet(t, 1, "#9b95ff", 1);
    sheet(t, -1, "#4abaff", 1.25);
    for (let i = 1; i <= 88; i++) {
      const x = (i * 971.1 + t * (4 + (i % 9))) % 1600;
      const y = (i * i * 31.7 + 900 - t * (6 + (i % 15))) % 900;
      ctx.fillStyle =
        "rgba(204,230,255," + (0.18 + 0.16 * Math.sin(i + t * 2)) + ")";
      ctx.beginPath();
      ctx.arc(x, y, 0.6 + (i % 4) * 0.28, 0, Math.PI * 2);
      ctx.fill();
    }
    canvas.style.opacity = String(smooth(ms / 600));
    mark.style.opacity = String(smooth((ms - 150) / 540));
    mark.style.transform = `translateY(${(1 - reveal) * 2.5}vh) rotateY(${(1 - reveal) * -68}deg) scale(${0.7 + 0.3 * reveal})`;
    sweep.setAttribute(
      "transform",
      `translate(${270 * smooth((ms - 750) / 1150)} 0) skewX(-17)`,
    );
    const word = smooth((ms - 780) / 700);
    label.style.opacity = String(word);
    label.style.transform = `translateY(${(1 - word) * 1.5}vh)`;
    root.style.opacity = String(1 - exit);
    root.querySelector<HTMLElement>(`.` + styles.signature)!.style.transform =
      `scale(${1 + 0.08 * exit})`;
  }

  function skip() {
    if (root.hidden) return false;
    delete library.dataset.intro;
    root.hidden = true;
    cancelAnimationFrame(frame);
    clearTimeout(timeout);
    canvas.width = canvas.height = 1;
    return true;
  }
  function revealLibrary() {
    cancelAnimationFrame(frame);
    clearTimeout(timeout);
    root.style.opacity = "0";
    // Keep the transparent intro above the tiles until they settle.
    // A click during the reveal skips it without opening an application.
    timeout = setTimeout(() => {
      library.dataset.intro = "arriving";
      timeout = setTimeout(skip, 1150);
    }, 600);
  }
  root.addEventListener("click", skip);
  function update(state: TvState) {
    if (!state.home) {
      skip();
      return;
    }
    if (!state.intro || seen === state.intro) return;
    seen = state.intro;
    if (!ctx || matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    skip();
    library.dataset.intro = "waiting";
    root.hidden = false;
    canvas.width = 1600;
    canvas.height = 900;
    draw(0);
    const start = performance.now();
    function tick(now: number) {
      if (now - start >= duration) return revealLibrary();
      draw(now - start);
      frame = requestAnimationFrame(tick);
    }
    frame = requestAnimationFrame(tick);
    timeout = setTimeout(revealLibrary, duration + 200);
  }
  return { update, skip };
}
