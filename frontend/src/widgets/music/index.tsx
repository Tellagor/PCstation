import {
  useEffect,
  useImperativeHandle,
  useRef,
  useState,
  type Ref,
} from "react";
import { Button } from "@/shared/ui";
import { playCue, send } from "@/shared/bridge";
import glass from "@/shared/ui/Glass.module.css";
import Search from "@/shared/assets/icons/search.svg";
import Skip from "@/shared/assets/icons/skip.svg";
import Play from "@/shared/assets/icons/play.svg";
import Pause from "@/shared/assets/icons/pause.svg";
import styles from "./MusicPanel.module.css";

import { useMusic } from "./model/useMusic";
import Heart from "@/shared/assets/icons/heart.svg";
export type MusicControls = { key: (key: string) => boolean };
const time = (seconds = 0) =>
  Math.floor(seconds / 60) +
  ":" +
  String(Math.floor(seconds % 60)).padStart(2, "0");

export function MusicPanel({
  ref,
  site,
  wallpaper,
  search,
}: {
  ref: Ref<MusicControls>;
  site: boolean;
  wallpaper: string;
  search: () => void;
}) {
  const { player, favorites, command, notice, liked } = useMusic();
  const [saved, showSaved] = useState(false);
  const tracks = saved ? favorites : player.tracks;
  const prefix = saved ? "saved:" : "track:";
  const [selected, select] = useState("search");
  const list = useRef<HTMLDivElement>(null);
  const rows = [
    ["search"],
    ["previous", "toggle", "next"],
    ["restart", "site"],
    ["quieter", "favorite", "louder"],
    ["favorites"],
    ...tracks.map((track) => [prefix + track.id]),
  ];
  const current = rows.flat().includes(selected) ? selected : "toggle";
  useEffect(() => {
    list.current
      ?.querySelector('[data-selected="true"]')
      ?.scrollIntoView({ block: "nearest" });
  }, [current]);
  function choose(action: string) {
    playCue("confirm");
    if (action === "search") return search();
    if (action === "favorites") {
      showSaved(!saved);
      select(action);
      return;
    }
    command(action);
    select(action.startsWith(prefix) || action === "panel" ? "toggle" : action);
  }
  useImperativeHandle(ref, () => ({
    key(key) {
      if (key === "Square" || (site && key === "Escape")) {
        choose(site ? "panel" : "site");
        return true;
      }
      if (site) return false;
      if (key === "Escape") send("back");
      if (key === "Enter") choose(current);
      const row = rows.findIndex((items) => items.includes(current));
      const col = rows[row].indexOf(current);
      let next: string | undefined;
      if (key === "ArrowLeft") next = rows[row][col - 1];
      if (key === "ArrowRight") next = rows[row][col + 1];
      if (key === "ArrowDown" || key === "ArrowUp") {
        const target = row + (key === "ArrowDown" ? 1 : -1);
        next = rows[target]?.[rows[target]?.length === 3 ? 1 : 0];
      }
      if (next) {
        playCue("move");
        select(next);
      }
      return true;
    },
  }));
  const control = (action: string, label: string) => ({
    "aria-label": label,
    "data-selected": !site && action === current,
    onClick: () => choose(action),
  });
  return (
    <>
      <div className={styles.stage}>
        {wallpaper && (
          <img className={styles.wallpaper} src={wallpaper} alt="" />
        )}
        {player.cover && (
          <img
            className={styles.cover}
            src={player.cover}
            alt=""
            referrerPolicy="no-referrer"
            key={player.cover}
            onError={(e) => (e.currentTarget.hidden = true)}
          />
        )}
        {!player.title && (
          <div className={styles.empty}>
            <span className={styles.disc}>
              <Play />
            </span>
            <strong>YouTube Music</strong>
            <small>△ Поиск　 R3 Голос　 □ Открыть сайт</small>
          </div>
        )}
      </div>
      <aside className={styles.shell} aria-label="YouTube Music">
        {wallpaper && (
          <img className={styles.wallpaper} src={wallpaper} alt="" />
        )}
        <section className={`${glass.glass} ${styles.panel}`}>
          <header>
            <span className={styles.disc}>
              <Play />
            </span>
            YouTube Music
          </header>
          <Button
            className={styles.search}
            {...control("search", "Поиск музыки")}
          >
            <Search />
            Поиск музыки <small>△</small>
          </Button>
          <div className={styles.now}>
            <strong>
              {player.title ||
                (player.outside ? "Открыта страница входа" : "Выбери трек")}
            </strong>
            <span>
              {notice ||
                player.artist ||
                (player.outside
                  ? "Нажми □ для управления сайтом"
                  : "Найди музыку или открой сайт")}
            </span>
            <progress value={player.elapsed || 0} max={player.duration || 1} />
            <div>
              <small>{time(player.elapsed)}</small>
              <label className={styles.volume}>
                <input
                  aria-label="Громкость музыки"
                  type="range"
                  min="0"
                  max="100"
                  step="1"
                  disabled={player.volume === undefined}
                  value={player.volume ?? 0}
                  onChange={(event) =>
                    command("volume:" + event.currentTarget.value)
                  }
                />
                <small>{player.volume ?? 0}%</small>
              </label>
              <small>{time(player.duration)}</small>
            </div>
          </div>
          <div className={styles.transport}>
            <Button {...control("previous", "Предыдущий трек")}>
              <Skip />
            </Button>
            <Button
              {...control("toggle", player.playing ? "Пауза" : "Воспроизвести")}
            >
              {player.playing ? <Pause /> : <Play />}
            </Button>
            <Button {...control("next", "Следующий трек")}>
              <Skip />
            </Button>
          </div>
          <div className={styles.options}>
            <Button {...control("restart", "С начала")}>С начала</Button>
            <Button
              {...control(site ? "panel" : "site", site ? "Панель" : "Сайт")}
            >
              □ {site ? "Панель" : "Сайт"}
            </Button>
          </div>
          <div className={styles.options}>
            <Button {...control("quieter", "Тише")}>L2 −</Button>
            <Button
              {...control("favorite", "В избранное")}
              aria-pressed={liked}
            >
              <Heart /> OPT
            </Button>
            <Button {...control("louder", "Громче")}>R2 +</Button>
          </div>
          <Button
            className={styles.saved}
            {...control("favorites", "Избранное")}
          >
            {saved ? "← К трекам" : "Избранное · " + favorites.length}{" "}
            <small>{saved ? "Избранное" : "→"}</small>
          </Button>
          <div className={styles.list} ref={list}>
            {site ? (
              <p>
                Левый стик — курсор, правый — прокрутка. Нажми × для выбора и □
                для возврата к плееру.
              </p>
            ) : tracks.length ? (
              tracks.map((track) => (
                <Button
                  key={track.id}
                  {...control(prefix + track.id, track.title)}
                >
                  <strong>{track.title}</strong>
                  <span>{track.artist}</span>
                </Button>
              ))
            ) : saved ? (
              <p>
                Нажми Options во время воспроизведения, чтобы сохранить трек в
                PCstation.
              </p>
            ) : (
              <p>
                △ Поиск по названию
                <br />
                R3 Голосовой поиск
                <br />□ Выбор на сайте
              </p>
            )}
          </div>
          <footer>{site ? "○ К панели" : "× Выбрать　 ○ В лаунчер"}</footer>
        </section>
      </aside>
    </>
  );
}
