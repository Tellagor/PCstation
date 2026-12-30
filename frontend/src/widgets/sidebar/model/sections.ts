import LibraryIcon from "@/shared/assets/icons/library.svg";
import ScreenIcon from "@/shared/assets/icons/screen.svg";
import WallpaperIcon from "@/shared/assets/icons/wallpaper.svg";
import TilesIcon from "@/shared/assets/icons/tiles.svg";
import StorageIcon from "@/shared/assets/icons/storage.svg";
import HelpIcon from "@/shared/assets/icons/help.svg";
export const sections = [
  ["Библиотека", LibraryIcon],
  ["Экран", ScreenIcon],
  ["Обои", WallpaperIcon],
  ["Плитки", TilesIcon],
  ["Хранилище", StorageIcon],
  ["Как пользоваться", HelpIcon],
] as const;
export enum Section {
  Library,
  Screen,
  Wallpaper,
  Tiles,
  Storage,
  Help,
}
