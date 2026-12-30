import glass from "@/shared/ui/Glass.module.css";
import styles from "./LauncherChrome.module.css";
import GamepadIcon from "@/shared/assets/icons/pad.svg";
import WifiIcon from "@/shared/assets/icons/wifi.svg";
import PlayIcon from "@/shared/assets/icons/play.svg";
import { Brand, Button } from "@/shared/ui";
import { MiniPlayer } from "@/widgets/music/MiniPlayer";
import type { TvState } from "@/shared/bridge";
import type { Entry } from "@/entities/tile";
type Props = { state: TvState; now: Date };
export function LauncherHeader({ state, now }: Props) {
  return (
    <header className={styles.header}>
      <Brand className={`${styles.line} ${styles.brand}`} />
      {state.home && state.musicActive && <MiniPlayer />}
      <div className={styles.line}>
        <div className={glass.glass} id="padStatus" hidden={!state.gamepad}>
          <GamepadIcon />
          DualSense
        </div>
        <div className={glass.glass}>
          <WifiIcon />
          <span id="network" className={styles.network}>
            {state.wifi || "Проверка сети…"}
          </span>
        </div>
        <time id="clock" className={styles.clock}>
          {now.toLocaleTimeString("ru", {
            hour: "2-digit",
            minute: "2-digit",
          })}
        </time>
      </div>
    </header>
  );
}
function Hint({ symbol, label }: { symbol?: string; label: string }) {
  return (
    <span className={styles.hint}>
      {symbol && <i>{symbol}</i>}
      {label}
    </span>
  );
}
export function LauncherFooter({ state, now }: Props) {
  return (
    <footer className={styles.footer}>
      <div className={styles.line} id="hints">
        {state.gamepad ? (
          <>
            <Hint label="↑ ↓ Ряд" />
            <Hint symbol="×" label="Выбрать" />
            <Hint label="Тачпад + △ Свернуть" />
            <Hint label="Тачпад + □ Закрыть" />
          </>
        ) : (
          "← → Выбор　 ↑ ↓ Ряд　 Enter Запуск　 Esc Закрыть"
        )}
      </div>
      <span id="date">
        {now.toLocaleDateString("ru", {
          weekday: "long",
          day: "numeric",
          month: "long",
        })}
      </span>
    </footer>
  );
}
export function LaunchDetails({
  state,
  entry,
  launch,
}: {
  state: TvState;
  entry?: Entry;
  launch: () => void;
}) {
  const steam =
    entry?.action === "play" && state.steam?.includes(entry.data.index);
  const steamGame =
    entry?.action === "play" && state.steamGames?.includes(entry.data.index);

  return (
    <div className={styles.hero}>
      <div id="kind" className={styles.kind}>
        {steam
          ? "Steam  /  Big Picture"
          : steamGame
            ? "Игра  /  Steam"
            : entry?.kind}
      </div>
      <h1 id="title" className={styles.title}>
        {entry?.name}
      </h1>
      <Button
        id="launch"
        onClick={launch}
        disabled={state.playing || state.opening}
        className={`${glass.glass} ${styles.launch}`}
      >
        <PlayIcon />
        <span id="verb">
          {entry?.running
            ? "Вернуться"
            : entry?.action === "play" && !steam
              ? "Играть"
              : "Открыть"}
        </span>
      </Button>
      <p id="status" className={styles.status} role="status">
        {state.update?.notice ? state.update.message : state.status}
      </p>
    </div>
  );
}
