// Render once at a fixed resolution so the artwork stays stable across HDMI and DPI changes.
export function landscape(canvas: HTMLCanvasElement) {
  const w = (canvas.width = 2240),
    h = (canvas.height = 1260);
  const c = canvas.getContext("2d")!;
  let seed = 375;
  const rand = () => (seed = (seed * 16807) % 2147483647) / 2147483647;
  const glow = c.createRadialGradient(1640, 730, 40, 1640, 730, 1500);
  ["#e1efff", "#789dc2", "#294966", "#101d37", "#070d1d"].forEach((v, i) =>
    glow.addColorStop(i / 4, v),
  );
  c.fillStyle = glow;
  c.fillRect(0, 0, w, h);
  for (let i = 0; i < 3500; i++) {
    c.fillStyle = "rgba(230,246,255," + rand() ** 3 * 0.88 + ")";
    const s = rand() * 2.2;
    c.fillRect(rand() * w, rand() * 810, s, s);
  }
  c.save();
  c.translate(1640, 550);
  c.rotate(-0.29);
  function rings(start: number) {
    for (let i = 0; i < 410; i++) {
      const r = 390 + rand() * 380;
      if (r > 590 && r < 614) continue;
      c.strokeStyle =
        "rgba(201,232,255," + rand() * (r < 570 ? 0.066 : 0.029) + ")";
      c.lineWidth = rand() * 2;
      c.beginPath();
      c.ellipse(0, 0, r, r * 0.111, 0, start, start + Math.PI);
      c.stroke();
    }
  }
  rings(Math.PI);
  const planet = c.createRadialGradient(-136, 138, 20, -90, 105, 446);
  ["#091122", "#111f38", "#294363", "#739ac0", "#d3efff"].forEach((v, i) =>
    planet.addColorStop([0, 0.6, 0.82, 0.96, 1][i], v),
  );
  c.fillStyle = planet;
  c.shadowBlur = 65;
  c.shadowColor = "#9ad6ff88";
  c.beginPath();
  c.arc(0, 0, 310, 0, Math.PI * 2);
  c.fill();
  c.shadowBlur = 0;
  c.save();
  c.clip();
  for (let i = 0; i < 1100; i++) {
    const y = rand() * 680 - 340;
    c.strokeStyle = "rgba(178,212,255," + rand() * 0.028 + ")";
    c.lineWidth = rand() * 4;
    c.beginPath();
    c.moveTo(-350, y);
    c.quadraticCurveTo(0, y + 96, 350, y);
    c.stroke();
  }
  c.restore();
  rings(0);
  c.restore();
  // Fractal ridgelines with atmospheric perspective and a forest in the foreground.
  for (let layer = 0; layer < 7; layer++) {
    const points = new Float32Array(w + 1);
    function ridge(a: number, b: number, amp: number) {
      if (b - a < 2) return;
      const m = (a + b) >> 1;
      points[m] = (points[a] + points[b]) / 2 + (rand() - 0.5) * amp;
      ridge(a, m, amp * 0.57);
      ridge(m, b, amp * 0.57);
    }
    ridge(0, w, 370);
    c.fillStyle = [
      "#536f90",
      "#395778",
      "#283f60",
      "#1c324f",
      "#10243e",
      "#09162b",
      "#050c19",
    ][layer];
    c.beginPath();
    c.moveTo(0, h);
    for (let x = 0; x <= w; x++) {
      const y =
        790 +
        layer * 61 +
        points[x] -
        Math.abs(x - 1390) * 0.14 +
        Math.sin(x / 260 + layer * 2) * 77;
      c.lineTo(x, y);
      if (layer >= 4 && rand() < 0.22) {
        const t = rand() ** 2 * (layer - 3) * 25;
        c.lineTo(x + t * 0.14, y - t);
        c.lineTo(x + t * 0.28, y);
      }
    }
    c.lineTo(w, h);
    c.fill();
  }
  const pixels = c.getImageData(0, 0, w, h);
  for (let i = 0; i < pixels.data.length; i += 4) {
    const d = (rand() - 0.5) * 8;
    for (let j = 0; j < 3; j++) pixels.data[i + j] += d;
  }
  c.putImageData(pixels, 0, 0);
}
