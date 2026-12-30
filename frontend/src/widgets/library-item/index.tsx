import styles from "./LibraryList.module.css";
import { Button } from "@/shared/ui";
import { CategorySelect } from "@/entities/tile";
import { send, type Target, type Item } from "@/shared/bridge";
import fallback from "@/shared/assets/icons/browser.svg?url";
import { Compatibility } from "./Compatibility";
export function LibraryItem({
  item,
  target,
  pick,
  image,
}: {
  item: Item;
  target: Target;
  pick: (target: Target) => void;
  image: string | null;
}) {
  const src =
    image ||
    ("app" in target && target.app === "Браузер" ? fallback : undefined);
  return (
    <li>
      <img
        hidden={!src}
        src={src}
        alt=""
        className={
          image?.startsWith("data:image/jpeg")
            ? `${styles.preview} ${styles.cover}`
            : styles.preview
        }
      />
      <span className={styles.gameInfo}>
        <strong>{item.name}</strong>
        {item.executable && (
          <span className={`${styles.path} muted`} title={item.executable}>
            {item.executable}
          </span>
        )}
        <CategorySelect
          aria-label={"Категория «" + item.name + "»"}
          value={item.category}
          onChange={(e) =>
            send("set_category", { ...target, category: e.target.value })
          }
        />
        {"index" in target && item.category === "game" && !item.steam && (
          <Compatibility item={item} index={target.index} />
        )}
      </span>
      <Button onClick={() => pick(target)}>
        {item.custom ? "Изменить обложку" : "Обложка"}
      </Button>
      <Button
        hidden={!item.custom}
        onClick={() => send("cover", { ...target, image: null })}
      >
        Сбросить
      </Button>
      {"index" in target && (
        <Button
          aria-label={"Удалить " + item.name + " из лаунчера"}
          onClick={() => send("remove", target)}
        >
          Удалить
        </Button>
      )}
    </li>
  );
}

type ListProps = {
  id: "appList" | "gameList";
  items: Item[];
  images: (string | null)[];
  pick: (target: Target) => void;
};
export function LibraryList({ id, items, images, pick }: ListProps) {
  return (
    <ul id={id} className={styles.list}>
      {items.map((item, index) => {
        const target = id === "appList" ? { app: item.name } : { index };
        return (
          <LibraryItem
            key={index}
            target={target}
            item={item}
            image={images[index]}
            pick={pick}
          />
        );
      })}
    </ul>
  );
}
