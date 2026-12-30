import { createFilePicker } from "@/features/artwork";
import { groupTiles } from "@/entities/tile";
import { sections, Section } from "./sections";
import { guide } from "./guide";
import {
  loadAppearance,
  applyAppearance,
  defaults,
  backgrounds,
  palettes,
} from "./appearance";
import type { Action, Row } from "./types";
import {
  el,
  send,
  playCue,
  type TvState,
  type Artwork,
  type PanelResult,
} from "@/shared/bridge";
import type { Entry } from "@/entities/tile";

type Model = {
  state: TvState;
  entries: Entry[];
  artwork: Artwork;
  select: (index: number) => void;
  launch: () => void;
};

export function createSidebarModel(redraw: () => void, model: Model) {
  const list = () => el("options");
  let hint = "",
    title = "";
  let rows: Row[] = [];
  const prefs = loadAppearance();
  const apply = () => applyAppearance(prefs);
  function persist() {
    apply();
    try {
      localStorage.setItem("pcstation.look", JSON.stringify(prefs));
    } catch {
      hint = "Не удалось сохранить оформление.";
    }
  }
  let active = false,
    expanded = false,
    section = Section.Library,
    position = 0,
    editing = -1;
  let actions: Action[] = [],
    monitor: Extract<PanelResult, { kind: "screen" }> | null = null,
    storage: Extract<PanelResult, { kind: "storage" }> | null = null,
    busy = false,
    hasWallpaper = false;
  function focusItem(index: number) {
    position = Math.min(Math.max(0, index), Math.max(0, actions.length - 1));
    redraw();
    const button = list().querySelector("button[data-current]");
    if (button) {
      const r = button.getBoundingClientRect(),
        box = list().getBoundingClientRect();
      if (r.top < box.top) list().scrollTop -= box.top - r.top;
      if (r.bottom > box.bottom) list().scrollTop += r.bottom - box.bottom;
    }
  }
  function caption(text: string) {
    rows.push({ kind: "caption", text });
  }
  function option(
    label: string,
    activate: () => void,
    value = "",
    adjust: Action["adjust"] = null,
    src: string | null = null,
  ) {
    const action: Action = {
      kind: "action",
      index: actions.length,
      label,
      activate,
      value,
      adjust,
      src,
    };
    actions.push(action);
    rows.push(action);
  }
  function setting(
    label: string,
    key: keyof typeof defaults,
    min: number,
    max: number,
    step: number,
    format: (n: number) => string = (n) => n + "%",
    wrap = false,
  ) {
    const change = (direction: number) => {
      let value = prefs[key] + direction * step;
      if (wrap) value = (value + max + 1) % (max + 1);
      prefs[key] = Math.max(min, Math.min(max, value));
      persist();
      rebuildOptions();
    };
    option(label, () => change(1), format(prefs[key]), change);
  }
  function reset(keys: (keyof typeof defaults)[]) {
    option("Сбросить настройки", () => {
      keys.forEach((key) => (prefs[key] = defaults[key]));
      persist();
      rebuildOptions();
    });
  }
  function request(kind: string, data = {}) {
    if (kind === "screen") busy = true;
    send("panel", { request: { kind, ...data } });
  }
  function showScreen() {
    caption("Интерфейс PCstation");
    setting("Яркость", "light", 35, 125, 5);
    setting(
      "Палитра",
      "palette",
      0,
      palettes.length - 1,
      1,
      (i) => palettes[i][0],
      true,
    );
    reset(["light", "palette"]);
    caption("Телевизор · HDMI");
    if (busy) hint = "Запрашиваю параметры телевизора…";
    if (!monitor) return;
    const current = monitor;
    if (current.brightness != null) {
      const change = (d: number) => {
        if (busy) return;
        request("screen", {
          brightness: Math.max(5, Math.min(100, current.brightness! + 5 * d)),
        });
        rebuildOptions();
      };
      option("Подсветка ТВ", () => change(1), current.brightness + "%", change);
    }
    if (current.options && current.options.length > 1) {
      const temperatures = [
        0, 4000, 5000, 6500, 7500, 8200, 9300, 10000, 11500,
      ];
      const change = (d: number) => {
        if (busy) return;
        const choices = current.options!;
        const index =
          (choices.indexOf(current.temperature) + d + choices.length) %
          choices.length;
        request("screen", { temperature: choices[index] });
        rebuildOptions();
      };
      option(
        "Температура ТВ",
        () => change(1),
        temperatures[current.temperature]
          ? temperatures[current.temperature] + " K"
          : "Авто",
        change,
      );
    }
    if (
      current.brightness == null &&
      !(current.options && current.options.length > 1)
    ) {
      caption("Управление ТВ по DDC/CI недоступно.");
    }
    if (current.failed) hint = "ТВ отклонил изменение.";
  }
  function showStorage() {
    if (storage?.sizes) {
      rows.push({ kind: "storage", sizes: storage.sizes });
      hint = "Размер данных в папке PCstation на этом ПК.";
    } else
      hint = storage?.error
        ? "Не удалось прочитать папку."
        : "Подсчитываю объём…";
    option("Обновить", () => {
      storage = null;
      request("storage");
      rebuildOptions();
    });
  }
  function coverTarget(index: number) {
    const entry = model.entries[index];
    return entry.action === "play"
      ? { index: entry.data.index }
      : { app: entry.name };
  }
  const picker = createFilePicker(redraw);
  function imageOptions(index: number) {
    const target = index < 0 ? null : coverTarget(index);
    option(
      "Изображения",
      () => picker.open(target, ["Изображения"]),
      "›",
      null,
      index < 0 ? null : model.artwork[index],
    );
    option("Выбрать файл", () => picker.open(target, []), "›");
  }
  function showLibrary() {
    for (const group of groupTiles(model.entries)) {
      if (!group.items.length) continue;
      caption(group.label);
      for (const { entry, index } of group.items) {
        option(
          entry.name,
          () => {
            close();
            model.select(index);
            model.launch();
          },
          "›",
          null,
          model.artwork[index],
        );
      }
    }
  }
  function showWallpaper() {
    imageOptions(-1);
    setting(
      "Оттенок",
      "backdrop",
      0,
      backgrounds.length - 1,
      1,
      (i) => backgrounds[i][0],
      true,
    );
    setting("Затемнение", "dim", 0, 80, 5);
    setting("Размытие", "blur", 0, 24, 2, (n) => n + " px");
    setting("Масштаб", "scale", 100, 150, 5);
    reset(["backdrop", "dim", "blur", "scale"]);
    if (hasWallpaper)
      option("Вернуть стандартные обои", () =>
        send("wallpaper", { image: "" }),
      );
  }
  function showTiles() {
    if (editing >= 0) {
      imageOptions(editing);
      option("Вернуть исходную", () =>
        send("cover", { ...coverTarget(editing), image: null }),
      );
      hint = "Для вертикальной плитки подойдёт изображение 2∶3.";

      return;
    }
    setting("Видимость неактивных", "opacity", 10, 100, 5);
    caption("Изменить обложку");
    model.entries.forEach((entry, i) =>
      option(
        entry.name,
        () => {
          editing = i;
          position = 0;
          list().scrollTop = 0;
          rebuildOptions();
        },
        "›",
        null,
        model.artwork[i],
      ),
    );
  }
  let page = 0;
  function showGuide() {
    function turn(step: number) {
      page = (page + step + guide.length) % guide.length;
      rebuildOptions();
    }
    option(
      guide[page].title,
      () => turn(1),
      `${page + 1} / ${guide.length}`,
      turn,
    );
    rows.push({ kind: "guide", page });
    hint = "← → Листать　× Дальше　○ Назад";
  }
  function rebuildOptions() {
    rows = [];
    actions = [];
    hint = "↑ ↓ Выбор　× Открыть　○ Назад";
    title = editing >= 0 ? model.entries[editing].name : sections[section][0];
    if (section === Section.Library) showLibrary();
    else if (section === Section.Screen) showScreen();
    else if (section === Section.Wallpaper) showWallpaper();
    else if (section === Section.Tiles) showTiles();
    else if (section === Section.Help) showGuide();
    else showStorage();
    if (
      (section === Section.Screen && !busy && !monitor?.failed) ||
      section === Section.Wallpaper
    )
      hint = "← → Изменить　○ Назад";
    focusItem(position);
  }
  window.panelResult = (data) => {
    if (data.kind === "pictures" || data.kind === "picture") {
      void picker.result(data);
      return;
    }
    if (data.kind === "screen") {
      monitor = data;
      busy = false;
    }
    if (data.kind === "storage") storage = data;
    if (
      expanded &&
      section === (data.kind === "screen" ? Section.Screen : Section.Storage)
    )
      rebuildOptions();
  };

  function expand(index: number) {
    if (picker.active()) picker.close();
    section = index;
    page = 0;
    expanded = true;
    editing = -1;
    position = 0;
    list().scrollTop = 0;

    if (section === Section.Screen && !busy) {
      monitor = null;
      request("screen");
    }
    if (section === Section.Storage) {
      storage = null;
      request("storage");
    }
    rebuildOptions();
    el("detail").animate(
      [
        { opacity: 0, translate: "-12px 0" },
        { opacity: 1, translate: "0 0" },
      ],
      { duration: 240 },
    );
  }
  function open() {
    if (!model.state.home || active) return;
    active = true;

    document.body.setAttribute("data-menu", "");
    redraw();
    playCue("move");
  }
  function collapse() {
    if (picker.active()) picker.close();
    editing = -1;
    expanded = false;
    redraw();
  }
  function close() {
    active = false;
    collapse();
    document.body.removeAttribute("data-menu");
  }
  function back() {
    playCue("back");
    if (editing >= 0) {
      position = editing + 1;
      editing = -1;
      rebuildOptions();
    } else if (expanded) collapse();
    else close();
  }
  function choose() {
    if (!expanded) {
      playCue("confirm");
      expand(section);
    } else if (actions[position]) {
      if (section !== Section.Library) playCue("confirm");
      actions[position].activate();
    }
  }
  function adjustOption(action: Action, step: number) {
    position = action.index;
    action.adjust?.(step);
    playCue("move");
  }
  function key(key: string) {
    if (picker.active()) return picker.key(key);
    if (key === "Escape") return back();
    if (key === "Enter") return choose();
    if (key === "ArrowUp" || key === "ArrowDown") {
      const step = key === "ArrowUp" ? -1 : 1;
      if (expanded) focusItem(position + step);
      else {
        section = Math.max(0, Math.min(sections.length - 1, section + step));
        redraw();
      }
      playCue("move");
    } else if (key === "ArrowRight" || key === "ArrowLeft") {
      if (!expanded) {
        if (key === "ArrowRight") choose();
        return;
      }
      const action = actions[position];
      if (action?.adjust) {
        adjustOption(action, key === "ArrowLeft" ? -1 : 1);
      } else if (key === "ArrowLeft") back();
    }
  }
  return {
    picker,
    getViewProps() {
      return {
        home: model.state.home,
        active,
        expanded,
        section,
        title,
        rows,
        position,
        hint,
        open,
        close,
        back,
        adjustOption,
        openSection(index: number) {
          playCue("confirm");
          expand(index);
        },
        selectOption(index: number) {
          focusItem(index);
          choose();
        },
      };
    },
    apply,
    active: () => active,
    open,
    key,
    sync(next: TvState, changed: boolean) {
      if (active && (!next.home || changed)) close();
      if (expanded && next.status && section === Section.Tiles)
        hint = next.status;
    },
    wallpaper(image: string) {
      hasWallpaper = !!image;
      if (expanded && section === Section.Wallpaper) rebuildOptions();
    },
    refresh() {
      if (
        expanded &&
        (section === Section.Library || section === Section.Tiles)
      )
        rebuildOptions();
    },
  };
}
