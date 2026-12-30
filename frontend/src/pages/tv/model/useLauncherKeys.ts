import { useEffect } from "react";
import { el } from "@/shared/bridge";

export function useLauncherKeys(go: () => void) {
  useEffect(() => {
    function handleKey(e: KeyboardEvent) {
      if (e.target === el("address") && e.key !== "Escape") {
        if (e.key === "Enter") {
          e.preventDefault();
          go();
        }
        return;
      }
      if (e.key.startsWith("Arrow") || ["Enter", "Escape"].includes(e.key)) {
        e.preventDefault();
        window.gamepad(e.key);
      }
    }
    document.addEventListener("keydown", handleKey);
    return () => document.removeEventListener("keydown", handleKey);
  }, [go]);
}
