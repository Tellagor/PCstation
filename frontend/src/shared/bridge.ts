export type Category = "game" | "application";
export type Target = { index: number } | { app: string };
export type Artwork = (string | null)[];
export interface UpdateState {
  current: string;
  tag: string | null;
  busy: boolean;
  message: string;
  blocked: boolean;
  prompt: boolean;
  notice: boolean;
}
export interface TvState {
  update?: UpdateState;
  games: string[];
  programs: string[];
  shortcuts: string[];
  categories?: Category[];
  running?: boolean[];
  steam?: number[];
  steamGames?: number[];
  home: boolean;
  intro: number;
  dark: boolean;
  browser: boolean;
  music?: boolean;
  musicSite?: boolean;
  musicActive?: boolean;
  google_prompt?: boolean;
  desktop: string | null;
  keyboard: boolean;
  gamepad: boolean;
  wifi: string;
  status: string;
  playing: boolean;
  opening: boolean;
}
export interface Item {
  xbox360?: boolean | null;
  autoXbox?: boolean;
  primaryTv?: boolean | null;
  autoPrimary?: boolean;
  supportsPrimary?: boolean;
  steam?: boolean;
  name: string;
  category: Category;
  custom: boolean;
  executable?: string;
}
export interface CenterState {
  update?: UpdateState;
  driver_ready: boolean;
  testing_rumble: boolean;
  games: Item[];
  apps: Item[];
  displays: { label: string; id: string }[];
  selected: string | null;
  display_missing: boolean;
  playing: boolean;
  controller_enabled: boolean;
  autostart: boolean;
  controller_error: boolean;
  controller_connected: boolean;
  mode: string;
  screen_active: boolean;
  tv_configured: boolean;
  visible: boolean;
  status: string;
}
export type PanelResult =
  | {
      kind: "screen";
      brightness?: number | null;
      temperature: number;
      options?: number[];
      failed?: boolean;
    }
  | { kind: "storage"; sizes?: number[]; error?: boolean }
  | {
      kind: "pictures";
      id: number;
      folders: string[];
      files: string[];
      error?: boolean;
    }
  | { kind: "picture"; id: number; data: string | null };
declare global {
  interface Window {
    ipc: { postMessage: (message: string) => void };
    setState: ((state: CenterState) => void) | ((state: TvState) => void);
    setArtwork: (items: Artwork) => void;
    clearGameForm: () => void;
    wallpaper: (image: string) => void;
    gamepad: (key: string) => void;
    voiceResult: (
      id: number,
      result: { processing?: boolean; text?: string; error?: string },
    ) => void;
    editField: () => void;
    showLocation: (url: string) => void;
    panelResult: (data: PanelResult) => void;
  }
}
export function send(action: string, data: object = {}) {
  window.ipc.postMessage(JSON.stringify({ action, ...data }));
}
export const playCue = (cue: "confirm" | "move" | "back") =>
  send("sound", { cue });
export const el = <T extends HTMLElement = HTMLElement>(id: string) =>
  document.getElementById(id) as T;
