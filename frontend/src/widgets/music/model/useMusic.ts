import { useEffect, useState } from "react";
import { send, playCue } from "@/shared/bridge";

type Track = { id: string; title: string; artist: string };
type Player = Partial<Track> & {
  outside?: boolean;
  idle?: boolean;
  playing?: boolean;
  elapsed?: number;
  duration?: number;
  search?: boolean;
  volume?: number;
  cover?: string;
  tracks: Track[];
};
declare global {
  interface Window {
    musicState?: (state: Player) => void;
    musicShortcut?: (action: string) => void;
  }
}

const storageKey = "pcstation.music.favorites";
function loadFavorites(): Track[] {
  try {
    const data = JSON.parse(localStorage.getItem(storageKey) ?? "[]");
    return Array.isArray(data)
      ? data.filter(
          (t) => /^[\w-]{11}$/.test(t?.id) && typeof t.title === "string",
        )
      : [];
  } catch {
    return [];
  }
}
const sendKey = (key: string) => send("music", { key });
let latest: Player = { tracks: [] };
export function resetMusic() {
  latest = { tracks: [] };
}

export function useMusic() {
  const [player, setPlayer] = useState(latest);
  const [favorites, setFavorites] = useState(loadFavorites);
  const [notice, setNotice] = useState("");
  const liked = favorites.some((track) => track.id === player.id);
  useEffect(() => {
    window.musicState = (data) => {
      if (!Array.isArray(data.tracks)) return;
      latest = data;
      setPlayer(data);
    };
    sendKey("status");
    const timer = window.setInterval(() => sendKey("status"), 950);
    return () => {
      clearInterval(timer);
      delete window.musicState;
    };
  }, []);
  useEffect(() => {
    if (!notice) return;
    const timer = window.setTimeout(() => setNotice(""), 2400);
    return () => clearTimeout(timer);
  }, [notice]);
  function command(action: string) {
    if (action !== "favorite") return sendKey(action);
    const { id, title, artist } = player;
    if (!id || !title) return setNotice("Сначала выбери трек");
    const next = liked
      ? favorites.filter((track) => track.id !== id)
      : [{ id, title, artist: artist || "" }, ...favorites];
    try {
      localStorage.setItem(storageKey, JSON.stringify(next));
      setFavorites(next);
      setNotice(liked ? "Удалено из избранного" : "Добавлено в избранное");
    } catch {
      setNotice("Не удалось сохранить избранное");
    }
  }
  useEffect(() => {
    window.musicShortcut = (action) => {
      if (!player.title) return;
      if (action !== "quieter" && action !== "louder") playCue("confirm");
      command(action);
    };
    return () => {
      delete window.musicShortcut;
    };
  });
  return { player, favorites, liked, notice, command };
}
