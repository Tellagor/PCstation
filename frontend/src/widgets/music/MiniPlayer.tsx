import { Button } from "@/shared/ui";
import glass from "@/shared/ui/Glass.module.css";
import Skip from "@/shared/assets/icons/skip.svg";
import Pause from "@/shared/assets/icons/pause.svg";
import Play from "@/shared/assets/icons/play.svg";
import Heart from "@/shared/assets/icons/heart.svg";
import { useMusic } from "./model/useMusic";
import styles from "./MiniPlayer.module.css";

export function MiniPlayer() {
  const { player, command, notice, liked } = useMusic();
  if (!player.title) return null;
  return (
    <section
      className={`${glass.glass} ${styles.mini}`}
      aria-label="Мини-плеер"
    >
      <div className={styles.art}>
        <Play />
        {player.cover && (
          <img
            alt=""
            src={player.cover}
            referrerPolicy="no-referrer"
            onError={(e) => (e.currentTarget.hidden = true)}
            key={player.cover}
          />
        )}
      </div>
      <div className={styles.meta}>
        <strong>{player.title}</strong>
        <small>{notice || player.artist || "YouTube Music"}</small>
      </div>
      <Button aria-label="Предыдущий трек" onClick={() => command("previous")}>
        <Skip />
        <small>L1</small>
      </Button>
      <Button
        aria-label={player.playing ? "Пауза" : "Воспроизвести"}
        onClick={() => command("toggle")}
      >
        {player.playing ? <Pause /> : <Play />}
        <small>L3</small>
      </Button>
      <Button aria-label="Следующий трек" onClick={() => command("next")}>
        <Skip />
        <small>R1</small>
      </Button>
      <Button
        aria-label="Избранное"
        aria-pressed={liked}
        onClick={() => command("favorite")}
      >
        <Heart />
        <small>OPT</small>
      </Button>
      <div className={styles.volume}>
        {player.volume ?? 0}%
        <small>
          <Button onClick={() => command("quieter")}>L2−</Button>{" "}
          <Button onClick={() => command("louder")}>R2+</Button>
        </small>
      </div>
    </section>
  );
}
