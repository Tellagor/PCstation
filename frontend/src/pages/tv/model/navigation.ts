import { el } from "@/shared/bridge";

export function scrollToCard(card: HTMLButtonElement) {
  const row = card.parentElement;
  if (!row) return;
  const edge = row.clientWidth * 0.025;
  if (
    card.offsetLeft < row.scrollLeft + edge ||
    card.offsetLeft + card.offsetWidth > row.scrollLeft + row.clientWidth - edge
  )
    row.scrollTo({
      left: card.offsetLeft + (card.offsetWidth - row.clientWidth) / 2,
    });
}

export function adjacentCard(card: HTMLButtonElement, key: string) {
  if (key === "ArrowLeft") return card.previousElementSibling;
  if (key === "ArrowRight") return card.nextElementSibling;
  const row = card.parentElement;
  if (!row) return null;
  const down = key === "ArrowDown" && row.id === "games";
  const up = key === "ArrowUp" && row.id === "apps";
  if (!down && !up) return null;
  const target = el(up ? "games" : "apps");
  if (target.hidden) return null;
  const center = card.offsetLeft + card.offsetWidth / 2 - row.scrollLeft;
  const distance = (tile: HTMLElement) =>
    Math.abs(
      tile.offsetLeft + tile.offsetWidth / 2 - target.scrollLeft - center,
    );
  const buttons = Array.from(target.querySelectorAll("button"));
  return buttons.length
    ? buttons.reduce((best, tile) =>
        distance(tile) < distance(best) ? tile : best,
      )
    : null;
}
