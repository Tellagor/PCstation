import { el } from "@/shared/bridge";
export const defaults = {
  light: 100,
  palette: 0,
  dim: 0,
  blur: 0,
  scale: 100,
  opacity: 40,
  backdrop: 0,
};

export const palettes = [
  ["Стандарт", ""],
  ["Тёплая", "sepia(.26) saturate(1.16)"],
  ["Холодная", "hue-rotate(15deg) saturate(1.25)"],
  ["Яркая", "saturate(1.55) contrast(1.08)"],
  ["Монохром", "grayscale(1)"],
];
export const backgrounds = [
  ["Оригинал", ""],
  ["Север", "hue-rotate(-48deg)"],
  ["Сумерки", "hue-rotate(65deg)"],
  ["Закат", "hue-rotate(145deg) saturate(1.65)"],
];

export function loadAppearance() {
  const prefs = { ...defaults };
  try {
    const saved = JSON.parse(localStorage.getItem("pcstation.look") || "{}");
    for (const key of Object.keys(defaults) as (keyof typeof defaults)[])
      if (Number.isFinite(saved[key])) prefs[key] = saved[key];
  } catch {}

  return prefs;
}
export function applyAppearance(prefs: typeof defaults) {
  el("launcher").style.filter =
    `brightness(${prefs.light}%) ${palettes[prefs.palette][1]}`;
  for (const image of [el("sky"), el("art")]) {
    image.style.filter = `${backgrounds[prefs.backdrop][1]} blur(${prefs.blur}px) brightness(${100 - prefs.dim}%)`;
    image.style.scale = String(prefs.scale / 100 + prefs.blur * 0.005);
  }
  el("tiles").style.setProperty("--idle", String(prefs.opacity / 100));
}
