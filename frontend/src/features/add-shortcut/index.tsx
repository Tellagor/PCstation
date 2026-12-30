import styles from "./ShortcutForm.module.css";
import type { FormEvent } from "react";
import { send, el } from "@/shared/bridge";
import { CategorySelect } from "@/entities/tile";
import { Button, Field } from "@/shared/ui";
function submit(event: FormEvent) {
  event.preventDefault();
  const value = (id: string) => el<HTMLInputElement>(id).value;
  send("add", {
    name: value("name"),
    executable: value("executable"),
    category: value("category"),
    arguments: value("arguments").split(/\r?\n/).filter(Boolean),
  });
}

export function AddShortcut() {
  return (
    <form id="gameForm" className={styles.form} onSubmit={submit}>
      <div className={styles.fields}>
        <Field label="Название">
          <input id="name" placeholder="Из Steam автоматически" maxLength={100} />
        </Field>
        <Field label="Путь к .exe или ссылка Steam">
          <input
            id="executable"
            required
            placeholder="steam://rungameid/2996040"
          />
        </Field>
      </div>
      <Field label="Категория">
        <CategorySelect id="category" />
      </Field>
      <details>
        <summary>Аргументы запуска</summary>
        <Field label="Один аргумент на строку">
          <textarea rows={2} id="arguments" />
        </Field>
      </details>
      <Button type="submit">Добавить ярлык</Button>
    </form>
  );
}
