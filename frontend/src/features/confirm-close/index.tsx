import { useImperativeHandle, useLayoutEffect, useRef, type Ref } from "react";
import { playCue } from "@/shared/bridge";
import { Button } from "@/shared/ui";
import glass from "@/shared/ui/Glass.module.css";
import styles from "./ConfirmClose.module.css";

export type CloseControls = { key: (key: string) => void };

export function ConfirmDialog({
  ref,
  title,
  description,
  cancelLabel,
  confirmLabel,
  onChoose,
}: {
  ref: Ref<CloseControls>;
  title: string;
  description: string;
  cancelLabel: string;
  confirmLabel: string;
  onChoose: (confirmed: boolean) => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const cancel = useRef<HTMLButtonElement>(null);
  const close = useRef<HTMLButtonElement>(null);

  useLayoutEffect(() => {
    const node = dialog.current!;
    node.showModal();
    cancel.current?.focus();
    return () => node.close();
  }, []);

  useImperativeHandle(ref, () => ({
    key(key) {
      if (key === "Escape" || key === "GamepadBack") return onChoose(false);
      if (key === "Enter")
        return onChoose(document.activeElement === close.current);
      const target =
        key === "ArrowLeft" || key === "ArrowUp"
          ? cancel.current
          : key === "ArrowRight" || key === "ArrowDown"
            ? close.current
            : null;
      if (target && document.activeElement !== target) {
        target.focus();
        playCue("move");
      }
    },
  }));

  return (
    <dialog
      ref={dialog}
      className={styles.overlay}
      aria-labelledby="close-title"
      aria-describedby="close-warning"
      onCancel={(event) => {
        event.preventDefault();
        onChoose(false);
      }}
    >
      <section className={`${glass.glass} ${styles.panel}`}>
        <h2 id="close-title">{title}</h2>
        <p id="close-warning">{description}</p>
        <div className={styles.actions}>
          <Button ref={cancel} onClick={() => onChoose(false)}>
            {cancelLabel}
          </Button>
          <Button ref={close} onClick={() => onChoose(true)}>
            {confirmLabel}
          </Button>
        </div>
        <small>← → Выбор　× Подтвердить　○ Отмена</small>
      </section>
    </dialog>
  );
}
