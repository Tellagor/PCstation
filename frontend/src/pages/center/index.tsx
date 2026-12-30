import styles from "./Center.module.css";
import type { CenterState, Artwork } from "@/shared/bridge";
import { Button, ImagePicker } from "@/shared/ui";
import { useArtworkPicker } from "@/features/artwork";
import { AddShortcut } from "@/features/add-shortcut";
import { LibraryList } from "@/widgets/library-item";
import { DisplaySettings } from "@/widgets/display-settings";

export function Center({
  state,
  artwork,
}: {
  state: CenterState;
  artwork: Artwork;
}) {
  const { input, pick, onPicture, feedback, resetWallpaper } =
    useArtworkPicker();
  return (
    <>
      <header className={styles.header}>
        <div>
          <h1 className={styles.title}>PCstation</h1>
          <p className="muted">Центр управления телевизором</p>
        </div>
        <span className={styles.indicator} id="mode">
          {state.mode}
        </span>
      </header>
      <main>
        <DisplaySettings state={state} />
        <section>
          <h2>Обои лаунчера</h2>
          <ImagePicker id="picture" ref={input} onChange={onPicture} />
          <Button id="choose" onClick={() => pick(null)}>
            Выбрать изображение
          </Button>{" "}
          <Button id="reset" onClick={resetWallpaper}>
            Вернуть стандартные
          </Button>{" "}
          <span id="feedback" role="status">
            {feedback}
          </span>
        </section>
        <section aria-labelledby="gamesHeading">
          <h2 id="gamesHeading">Ярлыки Windows и Steam</h2>
          <p className="muted">
            {state.driver_ready
              ? "ViGEmBus подключён. Эмуляция Xbox 360 включается при запуске выбранных игр из PCstation."
              : "ViGEmBus недоступен. Для эмуляции Xbox 360 установи драйвер и обнови список."}
          </p>
          <p
            id="empty"
            hidden={!!state.games.length}
            className={`muted ${styles.empty}`}
          >
            Добавь игру по ссылке Steam или укажи путь к файлу .exe.
          </p>
          <LibraryList
            id="gameList"
            items={state.games}
            images={artwork}
            pick={pick}
          />
          <AddShortcut />
        </section>
        <section>
          <h2>Встроенные плитки</h2>
          <p className="muted">
            Выбери обложку для каждой плитки. Лучше всего подойдут вертикальные
            изображения 2∶3.
          </p>
          <LibraryList
            id="appList"
            items={state.apps}
            images={artwork.slice(state.games.length)}
            pick={pick}
          />
        </section>
        <p
          id="status"
          className={styles.status + " muted"}
          role="status"
          aria-live="polite"
        >
          {state.status}
        </p>
      </main>
    </>
  );
}
