import styles from "./TileCard.module.css";
import SunsetIcon from "@/shared/assets/icons/sunset.svg";
import GlobeIcon from "@/shared/assets/icons/globe.svg";
import GamepadIcon from "@/shared/assets/icons/pad.svg";
import type { ComponentProps, CSSProperties } from "react";
import { Button } from "@/shared/ui";
import type { Entry } from "@/entities/tile";

function Sunset() {
  return (
    <>
      <SunsetIcon />
      <b>VI</b>
    </>
  );
}

type Props = ComponentProps<typeof Button> & {
  entry: Entry;
  image: string | null;
  index: number;
  order: number;
  selected: boolean;
};
export function TileCard({
  entry,
  image,
  index,
  order,
  selected,
  ...props
}: Props) {
  const { name, action, data } = entry;
  const browser = action === "browser" && !data;
  const music = action === "browser" && data && name === "YouTube Music";
  const youtube = music || (action === "browser" && data && name === "YouTube");
  const miami =
    action === "play" && /^(gta|grand theft auto)\s*(vi|6)$/i.test(name);
  const custom = browser || youtube || miami;
  const icon = image?.startsWith("data:image/bmp");
  const hue = (index * 57 + 190) % 360;
  const style = {
    "--order": Math.min(order, 6),
    "--artwork": icon ? 'url("' + image + '")' : undefined,
    background: custom
      ? undefined
      : `linear-gradient(145deg,hsl(${hue} 56% 53%),#121a33)`,
  } as CSSProperties;
  const classes = [
    styles.tile,
    browser && styles.browser,
    youtube && `${styles.browser} ${styles.youtube}`,
    music && styles.music,
    miami && styles.miami,
    icon && styles.auto,
    selected && styles.selected,
  ];
  return (
    <Button
      {...props}
      aria-label={entry.running ? name + ", запущено" : name}
      style={style}
      className={classes.filter(Boolean).join(" ")}
    >
      {youtube ? (
        <div className={styles.playMark} />
      ) : miami ? (
        <Sunset />
      ) : browser ? (
        <GlobeIcon />
      ) : (
        <GamepadIcon />
      )}
      {!custom && <span>{name}</span>}
      <img
        alt=""
        hidden={!image}
        src={image || undefined}
        className={icon ? styles.icon : ""}
      />
      {custom && <span>{name}</span>}
      {entry.running && <small className={styles.running}>Запущено</small>}
    </Button>
  );
}
