// Only installed in the dedicated, persistent Music WebView.
(() => {
  if (window !== window.top || location.origin !== "https://music.youtube.com")
    return;
  const storageKey = "pcstation.music.volume";
  const selector = "ytmusic-player video, video.html5-main-video";
  function restore(media: EventTarget | null) {
    if (!(media instanceof HTMLVideoElement) || !media.matches(selector))
      return;
    try {
      const saved = localStorage.getItem(storageKey);
      if (saved !== null && /^(100|[1-9]?\d)$/.test(saved)) {
        const volume = Number(saved) / 100;
        if (Math.abs(media.volume - volume) > 0.0001) media.volume = volume;
      }
    } catch {
      // Playback still works if browser storage is disabled.
    }
  }
  // Music can reuse the same element and write its own volume after "playing".
  // Only PCstation's explicit volume commands update the saved preference.
  for (const event of [
    "loadstart",
    "loadedmetadata",
    "play",
    "playing",
    "volumechange",
  ]) {
    document.addEventListener(event, (e) => restore(e.target), true);
  }
  document.addEventListener("yt-navigate-finish", () =>
    restore(document.querySelector(selector)),
  );
  restore(document.querySelector(selector));
})();
