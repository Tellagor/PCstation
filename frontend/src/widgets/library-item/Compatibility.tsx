import { send, type Item } from "@/shared/bridge";
import { Button } from "@/shared/ui";
import styles from "./LibraryList.module.css";

type ChoiceProps = {
  label: string;
  value?: boolean | null;
  automatic?: boolean;
  options: [string, string];
  change: (value: boolean | null) => void;
};

function Choice({ label, value, automatic, options, change }: ChoiceProps) {
  const [off, on] = options;
  return (
    <label className={styles.choice}>
      {label}
      <select
        value={value == null ? "auto" : String(value)}
        onChange={({ target }) =>
          change(target.value === "auto" ? null : target.value === "true")
        }
      >
        <option value="auto">Авто · {automatic ? on : off}</option>
        <option value="false">{off}</option>
        <option value="true">{on}</option>
      </select>
    </label>
  );
}

export function Compatibility({ item, index }: { item: Item; index: number }) {
  return (
    <details className={styles.compatibility}>
      <summary>
        Совместимость ·{" "}
        {(item.xbox360 ?? item.autoXbox) ? "Xbox 360" : "Без эмуляции"}
      </summary>
      <Choice
        label="Геймпад"
        value={item.xbox360}
        automatic={item.autoXbox}
        options={["Без эмуляции", "Xbox 360"]}
        change={(enabled) => send("set_xbox", { index, enabled })}
      />
      {item.xbox360 == null && (
        <Button onClick={() => send("set_xbox", { index, enabled: null })}>
          Проверить игру заново
        </Button>
      )}
      {item.supportsPrimary && (
        <>
          <Choice
            label="Экран"
            value={item.primaryTv}
            automatic={item.autoPrimary}
            options={["Обычный вывод на ТВ", "ТВ как основной"]}
            change={(enabled) => send("set_primary_tv", { index, enabled })}
          />
          <p className="muted">
            Если на ТВ чёрный экран, попробуй временно сделать ТВ основным.
            Windows может перенести туда панель задач и другие окна.
          </p>
        </>
      )}
    </details>
  );
}
