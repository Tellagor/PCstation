import styles from "./Toolbars.module.css";
import glass from "@/shared/ui/Glass.module.css";
import { Brand, Button } from "@/shared/ui";
import Mic from "@/shared/assets/icons/mic.svg";
import Search from "@/shared/assets/icons/search.svg";
import { send, type TvState } from "@/shared/bridge";

interface Props {
  state: TvState;
  wallpaper: string;
  search: boolean;
  voice: "idle" | "listening" | "processing";
  notice: string;
  toggleVoice: () => void;
  go: () => void;
  openAddress: () => void;
  historyBack: () => void;
}

export function Toolbars({
  state,
  wallpaper,
  search,
  voice,
  notice,
  toggleVoice,
  go,
  openAddress,
  historyBack,
}: Props) {
  const hint =
    voice === "listening"
      ? "Говори · R3 Завершить · ○ Отмена"
      : voice === "processing"
        ? "Распознаю речь…"
        : notice || state.status;
  return (
    <>
      <div id="desktop" className={styles.desktop} hidden={!state.desktop}>
        <Button id="home" onClick={() => send("back")}>
          ○ Домой
        </Button>
        <strong id="appName">{state.desktop}</strong>　 L Курсор　 R Прокрутка　
        × Нажать　 △ Клавиатура　 □ Esc
      </div>
      <section
        id="toolbar"
        className={styles.shell}
        data-search={search}
        hidden={
          !state.browser || state.google_prompt || (state.music && !search)
        }
      >
        {search && wallpaper && (
          <img className={styles.wallpaper} src={wallpaper} alt="" />
        )}
        <header className={styles.toolbar}>
          <Button
            id="back"
            className={glass.glass}
            onClick={() => send("back")}
          >
            ○ Домой
          </Button>
          <Button
            id="history"
            hidden={search}
            className={glass.glass}
            onClick={historyBack}
          >
            □ Назад
          </Button>
          {search && <Brand className={styles.brand} />}
          <div className={styles.center}>
            {search && (
              <h1>{state.music ? "Поиск в YouTube Music" : "Что ищем?"}</h1>
            )}
            <div className={styles.controls}>
              <label className={glass.glass}>
                <Search />
                <input
                  id="address"
                  type="text"
                  autoComplete="off"
                  spellCheck={false}
                  placeholder={
                    state.music
                      ? "Трек, исполнитель или альбом"
                      : "Запрос в Google или адрес сайта"
                  }
                  aria-label={
                    state.music ? "Поиск музыки" : "Поиск или адрес сайта"
                  }
                  onClick={openAddress}
                />
                {!search && (
                  <Button id="type" onClick={openAddress}>
                    △ Поиск
                  </Button>
                )}
              </label>
              <Button
                className={glass.glass}
                data-recording={voice === "listening"}
                onClick={toggleVoice}
                aria-label="Голосовой ввод"
                disabled={voice === "processing"}
              >
                <Mic />
                {voice === "listening" ? "Стоп" : "R3"}
              </Button>
              {search && (
                <Button
                  id="go"
                  className={styles.go}
                  disabled={voice !== "idle"}
                  onClick={go}
                >
                  △ Найти
                </Button>
              )}
            </div>
            {search && (
              <div id="browserError" role="status">
                {hint || "Введи фразу или нажми R3 и скажи её вслух"}
              </div>
            )}
          </div>
          <Button className={glass.glass} onClick={() => send("google_prompt")}>
            Google
          </Button>
        </header>
      </section>
    </>
  );
}
