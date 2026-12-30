import { createRef } from "react";
import { ConfirmDialog, type CloseControls } from "@/features/confirm-close";
import styles from "./Tv.module.css";
import { useLauncherKeys } from "./model/useLauncherKeys";
import { adjacentCard, scrollToCard } from "./model/navigation";
import { useClock } from "@/shared/lib/useClock";
import {
  LauncherHeader,
  LauncherFooter,
  LaunchDetails,
} from "./ui/LauncherChrome";
import { el, send, playCue, type Artwork, type TvState } from "@/shared/bridge";
import { library, type Entry } from "@/entities/tile";
import { Tiles } from "@/widgets/tiles";
import { resetMusic } from "@/widgets/music/model/useMusic";
import { Intro, createIntro } from "@/widgets/intro";
import { createSidebarModel, Sidebar } from "@/widgets/sidebar";
import { createKeyboard } from "@/widgets/keyboard";
import { landscape } from "@/features/wallpaper/landscape";

export function createTV(redraw: () => void) {
  let state: TvState = {
    games: [],
    programs: [],
    shortcuts: [],
    home: false,
    intro: 0,
    dark: false,
    browser: false,
    desktop: null,
    keyboard: false,
    gamepad: false,
    wifi: "",
    status: "",
    playing: false,
    opening: false,
  };
  let entries: Entry[] = [],
    artwork: Artwork = [],
    selected = 0,
    image = "";
  const cards: HTMLButtonElement[] = [];
  const closeControls = createRef<CloseControls>();
  let pendingClose: { index: number; name: string } | null = null;
  function finishClose(confirmed: boolean) {
    const target = pendingClose;
    if (!target) return;
    pendingClose = null;
    redraw();
    const entry = entries[target.index];
    if (
      confirmed &&
      state.home &&
      entry?.running &&
      entry.name === target.name
    ) {
      send("close_tile", target);
    } else {
      playCue("back");
    }
  }
  const sidebar = createSidebarModel(redraw, {
    get state() {
      return state;
    },
    get entries() {
      return entries;
    },
    get artwork() {
      return artwork;
    },
    select,
    launch,
  });
  const keyboard = createKeyboard(redraw, () => state);
  let googleSelection = 0;
  function chooseGoogle(index: number) {
    playCue("confirm");
    send("google", { choice: googleChoices[index].id });
  }
  function select(index: number, audible = false) {
    if (!cards[index]) return;
    if (audible && selected !== index) playCue("move");
    selected = index;
    redraw();
    scrollToCard(cards[selected]);
  }
  function launch() {
    const entry = entries[selected];
    if (
      !entry ||
      state.playing ||
      state.opening ||
      state.desktop ||
      el("launcher").hidden
    )
      return;
    playCue("confirm");
    send(entry.action, entry.data);
  }

  function View() {
    const now = useClock();
    useLauncherKeys(keyboard.go);
    return (
      <>
        <Intro />
        <main
          id="launcher"
          className={styles.launcher}
          hidden={
            !entries.length ||
            state.dark ||
            (state.browser && !state.google_prompt)
          }
          inert={!!state.desktop || sidebar.active() || !!state.google_prompt}
        >
          <canvas id="sky" className={styles.sky} />
          <img
            id="art"
            className={styles.art}
            hidden={!image}
            src={image || undefined}
            alt=""
          />
          <div className={styles.veil} />
          <LauncherHeader state={state} now={now} />

          <Tiles {...{ entries, selected, artwork, select, launch, cards }} />
          <LaunchDetails
            state={state}
            entry={entries[selected]}
            launch={launch}
          />
          <LauncherFooter state={state} now={now} />
        </main>
        <Sidebar model={sidebar} />
        {pendingClose ? (
          <ConfirmDialog
            ref={closeControls}
            key="close"
            title={`Закрыть «${pendingClose.name}»?`}
            description="Несохранённый прогресс может быть потерян."
            cancelLabel="Отмена"
            confirmLabel="Закрыть"
            onChoose={finishClose}
          />
        ) : state.home && state.update?.prompt && !sidebar.active() ? (
          <ConfirmDialog
            key="update"
            ref={closeControls}
            title={`Обновить PCstation до ${state.update.tag}?`}
            description="После загрузки PCstation перезапустится. Все настройки сохранятся."
            cancelLabel="Позже"
            confirmLabel="Обновить"
            onChoose={(confirmed) =>
              send("update", { request: confirmed ? "install" : "later" })
            }
          />
        ) : null}
        <keyboard.View state={state} wallpaper={image} />
        {state.google_prompt && (
          <GoogleSignIn selected={googleSelection} onChoose={chooseGoogle} />
        )}
      </>
    );
  }
  function connect() {
    const intro = createIntro();
    sidebar.apply();

    window.wallpaper = (value) => {
      image = value;
      redraw();
      sidebar.wallpaper(value);
    };
    window.setArtwork = (items) => {
      artwork = items;
      redraw();
      sidebar.refresh();
    };
    window.setState = (next: TvState) => {
      intro.update(next);
      next.programs ??= [];
      next.shortcuts ??= [];
      const returning = state.browser || state.desktop || state.dark;
      const changed =
        JSON.stringify([
          next.games,
          next.programs,
          next.shortcuts,
          next.categories,
        ]) !==
        JSON.stringify([
          state.games,
          state.programs,
          state.shortcuts,
          state.categories,
        ]);
      const entering =
        next.browser &&
        (!state.browser || (state.google_prompt && !next.google_prompt));
      if (next.google_prompt && !state.google_prompt) googleSelection = 0;
      const runningChanged =
        JSON.stringify(next.running) !== JSON.stringify(state.running);
      if (state.musicActive && !next.musicActive) resetMusic();
      state = next;
      document.body.toggleAttribute("data-dark", state.dark);

      if (changed || runningChanged) entries = library(state);
      if (
        pendingClose &&
        (changed ||
          !state.home ||
          !entries[pendingClose.index]?.running ||
          !state.gamepad)
      )
        pendingClose = null;
      sidebar.sync(next, changed);
      if (changed) {
        cards.length = 0;
        selected = Math.min(selected, entries.length - 1);
      }
      if ((!state.browser && !state.desktop) || state.google_prompt)
        keyboard.hide();
      redraw();
      if (
        !state.browser &&
        !state.dark &&
        !state.desktop &&
        (returning || changed)
      )
        select(selected);
      if (entering && !state.google_prompt && state.keyboard !== false)
        keyboard.openKeys("address");
    };
    window.gamepad = (key) => {
      if (intro.skip()) return;
      if (closeControls.current) {
        closeControls.current.key(key);
        return;
      }
      if (key.startsWith("Music:")) {
        if (
          !sidebar.active() &&
          !state.google_prompt &&
          (state.home || (state.music && !state.keyboard))
        )
          window.musicShortcut?.(key.slice(6));
        return;
      }
      if (key === "CloseTile") {
        const entry = entries[selected];
        if (state.home && !sidebar.active() && entry?.running) {
          pendingClose = { index: selected, name: entry.name };
          redraw();
        }
        return;
      }
      if (key === "GamepadBack") {
        if (
          !state.google_prompt &&
          !state.browser &&
          !state.desktop &&
          !sidebar.active()
        )
          return;
        key = "Escape";
      }
      if (state.google_prompt) {
        if (key === "Escape") chooseGoogle(googleChoices.length - 1);
        else if (key === "Enter") chooseGoogle(googleSelection);
        else if (
          ["ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight"].includes(key)
        ) {
          const direction = key === "ArrowUp" || key === "ArrowLeft" ? -1 : 1;
          googleSelection =
            (googleSelection + direction + googleChoices.length) %
            googleChoices.length;
          playCue("move");
          redraw();
        }
        return;
      }
      if (state.music && keyboard.musicKey(key)) return;
      if (state.browser || state.desktop) return keyboard.browserKey(key);
      if (sidebar.active()) return sidebar.key(key);
      if (
        key === "ArrowLeft" &&
        state.home &&
        cards[selected] &&
        !cards[selected].previousElementSibling
      )
        return sidebar.open();
      if (key === "Escape") send("back");
      if (key === "Enter") launch();
      const card = cards[selected];
      if (!card) return;
      const next = adjacentCard(card, key);
      if (next instanceof HTMLButtonElement) select(cards.indexOf(next), true);
    };
    send("ready");
    landscape(el<HTMLCanvasElement>("sky"));
  }
  return { View, connect };
}
import { GoogleSignIn, googleChoices } from "@/features/google-sign-in";
