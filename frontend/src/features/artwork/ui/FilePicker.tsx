import { Button } from "@/shared/ui";
import Folder from "@/shared/assets/icons/folder.svg";
import Picture from "@/shared/assets/icons/wallpaper.svg";
import type { createFilePicker } from "../model/createFilePicker";
import styles from "./FilePicker.module.css";

type Picker = ReturnType<typeof createFilePicker>;
export function FilePicker({ picker }: { picker: Picker }) {
  if (!picker.active()) return null;
  const {
    target,
    path,
    items,
    position,
    preview,
    message,
    loading,
    back,
    close,
    choose,
    select,
  } = picker.view();
  const current = items[position];
  const title = target ? "Обложка плитки" : "Обои лаунчера";
  return (
    <div className={styles.shade} onClick={close}>
      <section
        role="dialog"
        aria-modal="true"
        aria-label={title}
        className={styles.dialog}
        onClick={(e) => e.stopPropagation()}
      >
        <header>
          <Button onClick={back}>‹　Назад</Button>
          <h2>{title}</h2>
          <Button onClick={close}>Закрыть</Button>
        </header>
        <div className={styles.path}>
          {["Этот компьютер", ...path].join("　›　")}
        </div>
        <div className={styles.content}>
          <div id="fileList" className={styles.list}>
            {items.map(({ name, folder }, index) => (
              <Button
                key={name}
                data-current={position === index ? "" : undefined}
                onClick={() => (folder ? choose(index) : select(index))}
              >
                {folder ? <Folder /> : <Picture />}
                <span>{name}</span>
                {folder && "›"}
              </Button>
            ))}
            {!items.length && <p>{loading ? "Открываю папку…" : message}</p>}
          </div>
          <div className={styles.preview}>
            {preview ? (
              <img src={preview} data-cover={!!target} alt={current?.name} />
            ) : current?.folder ? (
              <Folder />
            ) : (
              <Picture />
            )}
            <strong>{current?.name || path.at(-1) || "Этот компьютер"}</strong>
            {preview ? (
              <Button onClick={() => choose()}>×　Применить</Button>
            ) : (
              <span role="status">
                {(current && message) ||
                  "JPG, PNG, WebP, BMP, GIF, AVIF до 16 МБ"}
              </span>
            )}
          </div>
        </div>
        <footer>
          <span>↑ ↓　Выбор</span>
          {current?.folder && <span>×　Открыть</span>}
          {preview && <span>×　Применить</span>}
          <span>○　Назад</span>
          <span>□　Закрыть</span>
        </footer>
      </section>
    </div>
  );
}
