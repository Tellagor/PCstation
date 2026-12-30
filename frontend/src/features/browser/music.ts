// Executed in the dedicated site view. Only control the site's own player.
(key: string, site: boolean, background = false) => {
  if (/^saved:[\w-]{11}$/.test(key)) {
    location.assign("https://music.youtube.com/watch?v=" + key.slice(6));
    return;
  }
  if (key.startsWith("search:")) {
    const target = new URL("https://music.youtube.com/search");
    const query = key.slice(7);
    target.searchParams.set("q", query);
    const field =
      location.origin === target.origin &&
      document.querySelector<HTMLInputElement>("ytmusic-search-box input");
    if (!field) return location.assign(target.href);
    // Let the site's own search keep playback alive when possible.
    const previous = location.href;
    field.focus();
    field.value = query;
    field.dispatchEvent(new Event("input", { bubbles: true, composed: true }));
    field.dispatchEvent(
      new KeyboardEvent("keydown", {
        key: "Enter",
        code: "Enter",
        keyCode: 13,
        which: 13,
        bubbles: true,
        composed: true,
      }),
    );
    setTimeout(() => {
      if (
        location.href === previous &&
        location.href !== target.href &&
        field.value === query
      )
        location.assign(target.href);
    }, 1200);
    return;
  }
  if (
    location.href === "about:blank" &&
    !document.querySelector("ytmusic-player-bar")
  )
    return { tracks: [], idle: true };
  if (location.origin !== "https://music.youtube.com")
    return { outside: true, tracks: [] };
  const bar = document.querySelector("ytmusic-player-bar");
  const media = document.querySelector<HTMLVideoElement>(
    "ytmusic-player video, video.html5-main-video",
  );
  const absolute = /^volume:(\d{1,3})$/.exec(key);
  if (media && (key === "quieter" || key === "louder" || absolute)) {
    let current = media.muted ? 0 : Math.round(media.volume * 100);
    try {
      const saved = localStorage.getItem("pcstation.music.volume");
      if (!media.muted && saved !== null && /^(100|[1-9]?\d)$/.test(saved))
        current = Number(saved);
    } catch {
      /* Use the actual player level when storage is disabled. */
    }
    const level = Math.min(
      100,
      Math.max(
        0,
        absolute ? Number(absolute[1]) : current + (key === "louder" ? 1 : -1),
      ),
    );
    try {
      localStorage.setItem("pcstation.music.volume", String(level));
    } catch {
      // Storage can be disabled independently of media controls.
    }
    media.volume = level / 100;
    if (media.muted && level > 0) media.muted = false;
  }
  const click = (selector: string) => {
    const button = bar?.querySelector<HTMLElement>(selector);
    if (button) button.click();
    return !!button;
  };
  if (key === "next") click(".next-button, #next-button");
  if (key === "previous") click(".previous-button, #previous-button");
  if (background && key !== "toggle") return;
  const links = Array.from(
    document.querySelectorAll<HTMLAnchorElement>(
      'ytmusic-responsive-list-item-renderer :is(.title,.flex-column:first-child) a[href*="watch?"], ytmusic-two-row-item-renderer .title a[href*="watch?"], ytmusic-card-shelf-renderer .title a[href*="watch?"]',
    ),
  ).filter((a) => a.getClientRects().length && a.textContent?.trim());
  const tracks = new Map<string, HTMLAnchorElement>();
  for (const link of links) {
    const id = new URL(link.href).searchParams.get("v");
    if (id && /^[\w-]{11}$/.test(id) && !tracks.has(id)) tracks.set(id, link);
    if (tracks.size >= 24) break;
  }
  if (/^track:[\w-]{11}$/.test(key)) {
    const id = key.slice(6);
    const link = tracks.get(id);
    if (link) link.click();
    else location.assign("https://music.youtube.com/watch?v=" + id);
    // The title and media here can still belong to the previous track.
    return;
  }
  if (key === "toggle") {
    if (
      !media?.currentSrc &&
      !bar?.querySelector(".title")?.textContent?.trim()
    ) {
      if (!background) tracks.values().next().value?.click();
    } else if (!click("#play-pause-button, .play-pause-button") && media) {
      if (media.paused) void media.play().catch(() => {});
      else media.pause();
    }
  }
  if (background) return;
  if (key === "restart" && media && Number.isFinite(media.duration))
    media.currentTime = 0;
  const toggle = document.querySelector("ytmusic-av-toggle");
  const video = toggle?.querySelector<HTMLElement>(
    "#video-button, .video-button, [tab-id='video'], [role='tab']:nth-of-type(2)",
  );
  const metadata = navigator.mediaSession?.metadata;
  const title =
    bar?.querySelector(".title")?.textContent?.trim() || metadata?.title || "";
  const stage = document.querySelector<HTMLElement>("ytmusic-player");
  const watch = location.pathname === "/watch" && !!title;
  // Keep the native player (including its controls and captions) intact.
  let style = document.getElementById("pcstation-stage");
  if (!style) {
    style = document.createElement("style");
    style.id = "pcstation-stage";
    document.head.append(style);
  }
  if (site || !watch || !stage || !media) {
    style.textContent = "";
  } else {
    if (!style.textContent)
      style.textContent = `
      ytmusic-player-page {position:fixed!important; inset:0!important; width:100vw!important; height:100vh!important; z-index:999!important; background:#08090d!important; transform:none!important}
      ytmusic-player-page #player-layout, ytmusic-player-page #player-container, ytmusic-player-page #player {width:100%!important; height:100%!important; max-width:none!important; max-height:none!important; margin:0!important; padding:0!important; transform:none!important}
      ytmusic-player-page #side-panel {display:none!important}
      ytmusic-player-page ytmusic-player {position:fixed!important; inset:0!important; width:100vw!important; height:100vh!important; background:#08090d!important}
      ytmusic-player video {object-fit:contain!important}
    `;
    const id = new URL(location.href).searchParams.get("v");
    if (
      id &&
      video &&
      video.getClientRects().length &&
      !video.matches("[disabled],[aria-disabled=true]") &&
      stage.dataset.pcVideo !== id
    ) {
      stage.dataset.pcVideo = id;
      if (
        !video.matches(
          "[selected],[aria-pressed=true],[aria-selected=true],.selected",
        )
      )
        video.click();
    }
  }
  if (!site) document.getElementById("pcstation-pointer")?.remove();
  const picture = bar?.querySelector<HTMLImageElement>(
    "img.image, .thumbnail-image-wrapper img, img",
  );
  const artwork = [
    picture?.currentSrc,
    picture?.src,
    metadata?.artwork[0]?.src,
  ].find((url) => url?.startsWith("https://"));
  const anchor =
    bar?.querySelector<HTMLAnchorElement>('a[href*="watch?"]') ??
    document.querySelector<HTMLAnchorElement>(
      'ytmusic-player-queue-item[play-button-state="playing"] a[href*="watch?"]',
    );
  const id =
    (anchor && new URL(anchor.href).searchParams.get("v")) ||
    new URL(location.href).searchParams.get("v");
  return {
    watchId:
      location.pathname === "/watch"
        ? new URL(location.href).searchParams.get("v")
        : undefined,
    ready: !!media && (media.readyState >= 1 || !!media.currentSrc),
    id: id && /^[\w-]{11}$/.test(id) ? id : undefined,
    cover: artwork,
    video: watch && !!media && !!stage && media.videoWidth > 0,
    volume: media
      ? Math.round(media.volume * 100) * (media.muted ? 0 : 1)
      : undefined,
    title: title.slice(0, 180),
    artist: (
      bar?.querySelector(".byline, .subtitle")?.textContent ||
      metadata?.artist ||
      ""
    )
      .trim()
      .slice(0, 160),
    playing: !!media && !media.paused,
    elapsed: media?.currentTime || 0,
    duration: media && Number.isFinite(media.duration) ? media.duration : 0,
    search: location.pathname === "/search",
    tracks: Array.from(tracks, ([id, a]) => ({
      id,
      title: a.textContent!.trim().slice(0, 150),
      artist: (
        a
          .closest(
            "ytmusic-responsive-list-item-renderer,ytmusic-two-row-item-renderer,ytmusic-card-shelf-renderer",
          )
          ?.querySelector(".secondary-flex-columns, .subtitle")?.textContent ??
        ""
      )
        .trim()
        .slice(0, 100),
    })),
  };
};
