import { useEffect, useRef } from "react";
export function useHorizontalWheel() {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const row = ref.current;
    if (!row) return;
    function scroll(event: WheelEvent) {
      if (
        !row ||
        event.ctrlKey ||
        Math.abs(event.deltaX) >= Math.abs(event.deltaY)
      )
        return;
      event.preventDefault();
      const unit = [1, 32, row.clientWidth][event.deltaMode] ?? 1;
      row.scrollBy({ left: event.deltaY * unit, behavior: "instant" });
    }
    row.addEventListener("wheel", scroll, { passive: false });
    return () => row.removeEventListener("wheel", scroll);
  }, []);
  return ref;
}
