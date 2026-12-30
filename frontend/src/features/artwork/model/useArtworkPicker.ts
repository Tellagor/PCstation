import { useState, useRef, type ChangeEvent } from "react";
import type { Target } from "@/shared/bridge";
import { encodeImage, saveArtwork } from "@/features/artwork/lib/image";

export function useArtworkPicker() {
  const [feedback, setFeedback] = useState("");
  const input = useRef<HTMLInputElement>(null);
  const target = useRef<Target | null>(null);
  function pick(next: Target | null) {
    target.current = next;
    input.current?.click();
  }
  async function onPicture(event: ChangeEvent<HTMLInputElement>) {
    const file = event.target.files?.[0];
    if (!file) return;
    const destination = target.current;
    event.target.value = "";
    try {
      const image = await encodeImage(file, destination, "center");
      saveArtwork(destination, image);
      setFeedback("");
    } catch {
      setFeedback("Не удалось прочитать изображение.");
    }
  }
  function resetWallpaper() {
    setFeedback("");
    saveArtwork(null, "");
  }
  return { input, feedback, pick, onPicture, resetWallpaper };
}
