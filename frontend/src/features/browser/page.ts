// Runs in the remote WebView. No native IPC bridge or global Windows input.
(key: string) => {
  const field = document.activeElement as HTMLInputElement | null;
  const editable =
    field?.matches(
      "textarea,input:not([type]),input:is([type=text],[type=email],[type=search],[type=tel],[type=password],[type=url],[type=number])",
    ) || field?.isContentEditable;
  if (key.startsWith("Dictate:")) {
    if (editable && field && !field.readOnly && field.type !== "password")
      document.execCommand("insertText", false, key.slice(8));
    return;
  }
  if (key === "Square") {
    history.back();
    return;
  }
  if (key === "ArrowUp" || key === "ArrowDown") {
    window.scrollBy(0, key === "ArrowUp" ? -180 : 180);
    return;
  }
  if (key === "ArrowLeft" || key === "ArrowRight") {
    const items = Array.from(
      document.querySelectorAll<HTMLInputElement>(
        "a[href],button,input,textarea,select,[contenteditable=true],[tabindex]",
      ),
    ).filter(
      (e) =>
        e.tabIndex >= 0 &&
        !e.disabled &&
        e.getClientRects().length &&
        getComputedStyle(e).visibility === "visible",
    );
    const i = field ? items.indexOf(field) : -1;
    const next =
      items[
        (i < 0
          ? key === "ArrowLeft"
            ? items.length - 1
            : 0
          : i + (key === "ArrowLeft" ? -1 : 1) + items.length) % items.length
      ];
    if (next) {
      next.focus({ preventScroll: true });
      next.scrollIntoView({ block: "center" });
      const previous = next.style.outline;
      next.style.outline = "3px solid #228aff";
      next.addEventListener("blur", () => (next.style.outline = previous), {
        once: true,
      });
    }
    return;
  }
  if (key === "Enter") {
    if (field && editable && !field.readOnly) {
      field.scrollIntoView({ block: "center" });
      return true;
    }
    if (field && field !== document.body) field.click();
    return;
  }
  if (!field || !editable) return;
  if (key === "Submit") {
    if (field.form) field.form.requestSubmit();
    else
      field.dispatchEvent(
        new KeyboardEvent("keydown", {
          key: "Enter",
          code: "Enter",
          bubbles: true,
        }),
      );
    return;
  }
  if (key.length === 1)
    document.execCommand(
      key === "⌫" ? "delete" : "insertText",
      false,
      key === "⌫" ? undefined : key,
    );
};
