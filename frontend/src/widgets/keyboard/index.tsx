import styles from "./Keyboard.module.css";
import { createRef } from "react";
import { MusicPanel, type MusicControls } from "@/widgets/music";
import { Toolbars } from "./ui/Toolbars";
import { KeyGrid } from "./ui/KeyGrid";
import { el, send, type TvState } from "@/shared/bridge";
export function createKeyboard(redraw: () => void, getState: () => TvState) {
  let hidden = true;
  const music = createRef<MusicControls>();
  const address = () => el<HTMLInputElement>("address");
  let currentUrl = "";
  window.showLocation = (url: string) => {
    currentUrl = url;
    if (hidden || target !== "address") address().value = url;
  };
  const page = (key: string) => send("page", { key });
  let request = 0;
  let voice: "idle" | "listening" | "processing" = "idle";
  let notice = "";
  function cancelVoice() {
    if (voice !== "idle") send("voice", { operation: "cancel", id: request });
    voice = "idle";
    notice = "";
  }
  function toggleVoice() {
    if (!getState().browser || voice === "processing") return;
    if (hidden) openKeys("address");
    if (voice === "listening") {
      voice = "processing";
      send("voice", { operation: "stop", id: request });
    } else {
      voice = "listening";
      notice = "";
      send("voice", { operation: "start", id: ++request });
    }
    redraw();
  }
  window.voiceResult = (id, result) => {
    if (id !== request || hidden || voice === "idle") return;
    voice = result.processing ? "processing" : "idle";
    notice = result.error ?? "";
    if (result.text) {
      if (target === "address") {
        address().value = result.text.replace(/[.。]$/, "");
        address().focus();
        address().setSelectionRange(
          address().value.length,
          address().value.length,
        );
      } else page("Dictate:" + result.text);
    }
    redraw();
  };
  const layouts = [
    ["1234567890", "qwertyuiop", "asdfghjkl", "zxcvbnm./-"],
    ["1234567890", "йцукенгшщзхъ", "фывапролджэ", "ячсмитьбюё"],
    [
      "1234567890",
      "!@#$%^&*()",
      "_+-=;:,.?/",
      "[]{}<>|~" + String.fromCharCode(34, 39, 92, 96),
    ],
  ];
  let language = 1,
    caps = false,
    row = 1,
    column = 0,
    target = "address",
    keys: string[][] = [];
  function drawKeys() {
    keys = layouts[language].map((line) =>
      Array.from(caps ? line.toUpperCase() : line),
    );
    keys.push([
      "РУС",
      "ENG",
      "#+=",
      "⇧",
      "Пробел",
      "⌫",
      target === "address" ? "Найти" : "Готово",
    ]);
    row = (row + keys.length) % keys.length;
    column = Math.min(column, keys[row].length - 1);
    redraw();
  }
  function openKeys(mode: string) {
    if (!hidden && mode === target) return;
    cancelVoice();
    target = mode;
    hidden = false;
    row = 1;
    column = 0;
    drawKeys();
    if (mode === "address") {
      address().value = "";
      address().focus();
    }
    send("keyboard", { open: true, search: mode === "address" });
  }
  window.editField = () => openKeys("field");
  function closeKeys() {
    cancelVoice();
    if (target === "address") address().value = currentUrl;
    hidden = true;
    redraw();
    send("keyboard", { open: false });
  }
  function go() {
    if (voice !== "idle") return;
    if (!address().value.trim()) {
      address().focus();
      return;
    }
    const query = address().value;
    closeKeys();
    send("navigate", { address: query });
  }
  function press(value: string) {
    if (voice !== "idle") return;
    notice = "";
    if (value === "Найти") return go();
    if (value === "Готово") {
      closeKeys();
      if (!getState().desktop) page("Submit");
      return;
    }
    if (value === "⇧") caps = !caps;
    else if (["РУС", "ENG", "#+="].includes(value))
      language = ["ENG", "РУС", "#+="].indexOf(value);
    else {
      const text = value === "Пробел" ? " " : value;
      if (target === "field") page(text);
      else {
        const start = address().selectionStart!,
          end = address().selectionEnd!;
        const deleting = text === "⌫";
        address().setRangeText(
          deleting ? "" : text,
          deleting && start === end ? Math.max(0, start - 1) : start,
          end,
          "end",
        );
        address().scrollLeft = address().scrollWidth;
      }
    }
    drawKeys();
  }
  function browserKey(key: string) {
    if (key === "Voice") return toggleVoice();
    if (voice !== "idle") {
      if (key === "Escape") {
        cancelVoice();
        redraw();
      } else if (key === "Enter") toggleVoice();
      return;
    }
    if (hidden) {
      if (key === "Triangle") openKeys("address");
      else if (key === "Escape") send("back");
      else page(key);
      return;
    }
    if (key === "Escape") {
      closeKeys();
      if (target === "address" && !currentUrl && !getState().music)
        send("back");
      return;
    }
    if (key === "Enter") return press(keys[row][column]);
    if (key === "Square") return press("⌫");
    if (key === "Triangle")
      return press(target === "field" ? "Готово" : "Найти");
    if (key === "ArrowUp") row--;
    if (key === "ArrowDown") row++;
    if (key === "ArrowLeft" || key === "ArrowRight") {
      const count = keys[row].length;
      column = (column + (key === "ArrowLeft" ? -1 : 1) + count) % count;
    }
    drawKeys();
  }

  function View({ state, wallpaper }: { state: TvState; wallpaper: string }) {
    return (
      <>
        {state.music &&
          !state.google_prompt &&
          (hidden || target === "field") && (
            <MusicPanel
              ref={music}
              site={!!state.musicSite}
              wallpaper={wallpaper}
              search={() => openKeys("address")}
            />
          )}
        <Toolbars
          state={state}
          wallpaper={wallpaper}
          search={!hidden && target === "address"}
          voice={voice}
          notice={notice}
          toggleVoice={toggleVoice}
          go={go}
          openAddress={() => openKeys("address")}
          historyBack={() => page("Square")}
        />
        <div id="keyboard" className={styles.keyboard} hidden={hidden}>
          <div id="keyInfo" className={styles.keyInfo}>
            {target === "field" && (notice || voice !== "idle") ? (
              notice ||
              (voice === "listening"
                ? "Говори · R3 Завершить · ○ Отмена"
                : "Распознаю…")
            ) : (
              <>
                <span>
                  <i>×</i> Ввод
                </span>
                <span>
                  <i>□</i> Удалить
                </span>
                <span>
                  <i>△</i> {target === "address" ? "Найти" : "Готово"}
                </span>
                {state.browser && <span>R3　Голос</span>}
                <span>
                  <i>○</i> Назад
                </span>
              </>
            )}
          </div>
          <KeyGrid
            keys={keys}
            row={row}
            column={column}
            onPress={(y, x) => {
              row = y;
              column = x;
              press(keys[y][x]);
            }}
          />
        </div>
      </>
    );
  }
  return {
    View,
    musicKey: (key: string) => {
      if (!hidden || !music.current || key === "Voice" || key === "Triangle")
        return false;
      return music.current.key(key);
    },
    browserKey,
    go,
    openKeys,
    hide: () => {
      cancelVoice();
      hidden = true;
    },
  };
}
