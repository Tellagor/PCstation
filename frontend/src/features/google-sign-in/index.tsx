import { Button } from "@/shared/ui";
import glass from "@/shared/ui/Glass.module.css";
import styles from "./GoogleSignIn.module.css";

export const googleChoices = [
  { id: "sign_in", label: "Войти в Google" },
  { id: "windows_browser", label: "Открыть в браузере Windows" },
  { id: "later", label: "Позже" },
] as const;

export function GoogleSignIn({
  selected,
  onChoose,
}: {
  selected: number;
  onChoose: (index: number) => void;
}) {
  return (
    <div className={styles.overlay}>
      <section
        className={`${glass.glass} ${styles.dialog}`}
        role="dialog"
        aria-modal="true"
        aria-labelledby="google-title"
        aria-describedby="google-description"
      >
        <h2 id="google-title">Вход в Google</h2>
        <p id="google-description">
          Войди в Google, чтобы пользоваться аккаунтом в браузере PCstation.
          Если Google заблокирует вход, открой страницу в браузере Windows.
        </p>
        <div className={styles.actions}>
          {googleChoices.map((choice, index) => (
            <Button
              key={choice.id}
              className={index === selected ? styles.selected : undefined}
              onClick={() => onChoose(index)}
            >
              {choice.label}
            </Button>
          ))}
        </div>
        <p className={styles.hint}>↑ ↓ Выбор　× Подтвердить　○ Позже</p>
      </section>
    </div>
  );
}
