import styles from "./Tiles.module.css";
import { groupTiles, TileCard, type Entry } from "@/entities/tile";
import type { Artwork } from "@/shared/bridge";
import { useHorizontalWheel } from "./model/useHorizontalWheel";

type Props = {
  entries: Entry[];
  selected: number;
  artwork: Artwork;
  select: (index: number, audible?: boolean) => void;
  launch: () => void;
  cards: HTMLButtonElement[];
};
type Group = ReturnType<typeof groupTiles>[number];

function TileRow({
  group,
  entries,
  selected,
  artwork,
  cards,
  select,
  launch,
}: Props & { group: Group }) {
  const ref = useHorizontalWheel();
  return (
    <div
      ref={ref}
      id={group.id}
      className={styles.tileRow}
      role="group"
      aria-label={group.label}
      hidden={!group.items.length}
    >
      {group.items.map(({ entry, index }, order) => {
        const sameRow = entries[selected]?.isGame === entry.isGame;
        return (
          <TileCard
            key={index}
            ref={(node) => {
              if (node) cards[index] = node;
            }}
            entry={entry}
            index={index}
            order={order}
            image={artwork[index]}
            selected={selected === index}
            onMouseDown={(event) => {
              if (!sameRow) event.preventDefault();
            }}
            onFocus={(event) =>
              select(index, event.currentTarget.matches(":focus-visible"))
            }
            onClick={() => {
              select(index, !sameRow);
              if (sameRow) launch();
            }}
          />
        );
      })}
    </div>
  );
}

export function Tiles(props: Props) {
  const groups = groupTiles(props.entries);
  const active = props.entries[props.selected];
  const showApps = groups[0].items.length > 0 && active && !active.isGame;
  return (
    <div
      id="tiles"
      className={
        showApps ? `${styles.tiles} ${styles.appsActive}` : styles.tiles
      }
    >
      <div id="tile-track" className={styles.tileTrack}>
        {groups.map((group) => (
          <TileRow key={group.id} group={group} {...props} />
        ))}
      </div>
    </div>
  );
}
