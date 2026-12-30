import type { ComponentProps } from "react";
export function CategorySelect(props: ComponentProps<"select">) {
  return (
    <select {...props}>
      <option value="game">Игра</option>
      <option value="application">Приложение</option>
    </select>
  );
}
