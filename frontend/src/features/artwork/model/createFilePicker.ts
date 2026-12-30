import { playCue, send, type PanelResult, type Target } from "@/shared/bridge";
import { encodeImage, saveArtwork } from "../lib/image";

type Item = { name: string; folder: boolean };
type Result = Extract<PanelResult, { kind: "pictures" | "picture" }>;

export function createFilePicker(redraw: () => void) {
  let active = false,
    loading = false;
  let target: Target | null = null;
  let path: string[] = [],
    items: Item[] = [];
  let position = 0,
    serial = 0;
  let restore = "";
  let preview = "",
    message = "";
  let timer: number | undefined;

  function invalidate() {
    window.clearTimeout(timer);
    serial++;
    preview = "";
    message = "";
  }
  function load() {
    invalidate();
    items = [];
    loading = true;
    redraw();
    send("panel", { request: { kind: "pictures", path, id: serial } });
  }
  function open(destination: Target | null, initial: string[]) {
    target = destination;
    active = true;
    position = 0;
    restore = "";
    path = initial;
    load();
  }
  function close() {
    active = false;
    invalidate();
    items = [];
    redraw();
  }
  function back() {
    playCue("back");
    if (!path.length) return close();
    restore = path.pop()!;
    load();
  }
  function select(index: number) {
    invalidate();
    position = Math.max(0, Math.min(index, items.length - 1));
    const item = items[position];
    if (item && !item.folder) {
      message = "Загружаю…";
      timer = window.setTimeout(
        () =>
          send("panel", {
            request: { kind: "picture", path, name: item.name, id: serial },
          }),
        220,
      );
    }
    redraw();
    document
      .querySelector("#fileList [data-current]")
      ?.scrollIntoView({ block: "nearest" });
  }
  function choose(index = position) {
    const item = items[index];
    if (!item) return;
    if (item.folder) {
      playCue("confirm");
      restore = "";
      path.push(item.name);
      position = 0;
      load();
    } else if (index !== position) select(index);
    else if (preview) {
      playCue("confirm");
      saveArtwork(target, preview);
      close();
    }
  }
  function key(key: string) {
    if (key === "Square") {
      playCue("back");
      return close();
    }
    if (key === "Escape" || key === "ArrowLeft") return back();
    if (key === "Enter" || (key === "ArrowRight" && items[position]?.folder))
      return choose();
    if (items.length && (key === "ArrowUp" || key === "ArrowDown")) {
      playCue("move");
      select(position + (key === "ArrowUp" ? -1 : 1));
    }
  }
  async function result(data: Result) {
    if (!active || data.id !== serial) return;
    if (data.kind === "pictures") {
      loading = false;
      items = [
        ...data.folders.map((name) => ({ name, folder: true })),
        ...data.files.map((name) => ({ name, folder: false })),
      ];
      if (!items.length) {
        message = data.error
          ? "Нет доступа к папке"
          : "Нет подходящих изображений";
        redraw();
      } else
        select(
          Math.max(
            0,
            items.findIndex((item) => item.folder && item.name === restore),
          ),
        );
      return;
    }
    try {
      if (!data.data) throw Error();
      const image = await encodeImage(data.data, target, "tv");
      if (data.id !== serial) return;
      preview = image;
      message = "";
    } catch {
      if (data.id !== serial) return;
      message = "Не удалось открыть изображение";
    }
    redraw();
  }
  return {
    open,
    close,
    key,
    result,
    active: () => active,
    view: () => ({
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
    }),
  };
}
