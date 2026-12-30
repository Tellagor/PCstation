import type { TvState } from "@/shared/bridge";
export type Entry = {
  name: string;
  isGame: boolean;
  kind: string;
  running: boolean;
} & (
  | { action: "play" | "desktop"; data: { index: number } }
  | { action: "browser"; data?: { shortcut: number } }
);
export function library(state: TvState): Entry[] {
  const raw = [
    ...state.games.map((name, index) => ({
      name,
      action: "play" as const,
      data: { index },
    })),
    { name: "Браузер", action: "browser" as const },
    ...(state.programs ?? []).map((name, index) => ({
      name,
      action: "desktop" as const,
      data: { index },
    })),
    ...(state.shortcuts ?? []).map((name, shortcut) => ({
      name,
      action: "browser" as const,
      data: { shortcut },
    })),
  ];
  return raw.map((entry, i) => {
    const isGame =
      (state.categories?.[i] ??
        (entry.action === "play" ? "game" : "application")) === "game";
    return {
      ...entry,
      running: !!state.running?.[i],
      isGame,
      kind:
        (isGame ? "Игра" : "Приложение") +
        "  /  " +
        (entry.action === "browser" ? "Chromium" : "Windows"),
    };
  });
}

export { CategorySelect } from "./ui/CategorySelect";
export { TileCard } from "./ui/TileCard";

export function groupTiles(entries: Entry[]) {
  const indexed = entries.map((entry, index) => ({ entry, index }));
  return [
    {
      id: "games",
      label: "Игры",
      items: indexed.filter(({ entry }) => entry.isGame),
    },
    {
      id: "apps",
      label: "Приложения и ярлыки",
      items: indexed.filter(({ entry }) => !entry.isGame),
    },
  ];
}
