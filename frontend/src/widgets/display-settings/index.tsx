import styles from "./DisplaySettings.module.css";
import { send, type CenterState } from "@/shared/bridge";
import { Button, Field } from "@/shared/ui";
import type { ReactNode } from "react";

type ToggleProps = {
  id: "controller" | "autostart";
  label: string;
  checked: boolean;
  disabled?: boolean;
  children?: ReactNode;
};
function Toggle({ id, label, checked, disabled, children }: ToggleProps) {
  return (
    <div className={styles.controller}>
      <label>
        <input
          id={id}
          type="checkbox"
          checked={checked}
          disabled={disabled}
          onChange={(event) =>
            send("set_" + id, { enabled: event.target.checked })
          }
        />
        <span>{label}</span>
      </label>
      {children}
    </div>
  );
}
function DisplayAction({
  id,
  disabled,
  label,
}: {
  id: "show" | "dark" | "hide" | "refresh";
  disabled?: boolean;
  label: string;
}) {
  return (
    <Button
      id={id}
      className={id === "show" ? "primary" : undefined}
      disabled={disabled}
      onClick={() => send(id)}
    >
      {label}
    </Button>
  );
}
export function DisplaySettings({ state }: { state: CenterState }) {
  const waiting = state.controller_enabled && !state.controller_connected;
  const available =
    state.screen_active || (!state.controller_enabled && state.tv_configured);
  const status = state.controller_error
    ? "Ввод недоступен"
    : state.controller_connected
      ? "DualSense подключён"
      : "DualSense отключён";
  return (
    <section aria-labelledby="displayHeading">
      <h2 id="displayHeading">Экран</h2>
      <div className={styles.picker}>
        <Field label="Дисплей Windows">
          <select
            id="display"
            value={state.selected ?? ""}
            disabled={state.playing || !state.displays.length}
            onChange={(e) => send("select", { id: e.target.value })}
          >
            {(state.display_missing || !state.displays.length) && (
              <option disabled value="">
                {state.display_missing
                  ? "Выбранный дисплей недоступен"
                  : "Нет активных дисплеев"}
              </option>
            )}
            {state.displays.map((d) => (
              <option key={d.id} value={d.id}>
                {d.label}
              </option>
            ))}
          </select>
        </Field>
        <DisplayAction id="refresh" label="Обновить" />
      </div>
      <div className={styles.actions}>
        <DisplayAction
          id="show"
          label="Открыть на ТВ"
          disabled={waiting || !available}
        />
        <DisplayAction
          id="dark"
          label="Чёрный экран"
          disabled={waiting || !state.screen_active}
        />
        <DisplayAction id="hide" label="Закрыть" disabled={!state.visible} />
      </div>
      <Toggle
        id="controller"
        label="Управление с DualSense"
        checked={state.controller_enabled}
        disabled={state.controller_error}
      >
        <span className="muted" id="controllerStatus" role="status">
          {status}
        </span>
      </Toggle>
      <div className={styles.actions}>
        <Button
          disabled={
            !state.controller_connected || state.playing || state.testing_rumble
          }
          onClick={() => send("test_rumble")}
          title={
            state.playing
              ? "Сначала выйди из игры"
              : "Два импульса на DualSense"
          }
        >
          {state.testing_rumble ? "Проверка вибрации…" : "Проверить вибрацию"}
        </Button>
      </div>
      <Toggle
        id="autostart"
        label="Запускать вместе с Windows"
        checked={state.autostart}
      />
    </section>
  );
}
