import styles from "./KeyGrid.module.css";
import { Button } from "@/shared/ui";

function Key({
  value,
  selected,
  onPress,
}: {
  value: string;
  selected: boolean;
  onPress: () => void;
}) {
  return (
    <Button
      className={selected ? styles.selected : ""}
      style={{ flex: value === "Пробел" ? 2.5 : undefined }}
      onMouseDown={(event) => event.preventDefault()}
      onClick={onPress}
    >
      {value}
    </Button>
  );
}
type Props = {
  keys: string[][];
  row: number;
  column: number;
  onPress: (y: number, x: number) => void;
};
export function KeyGrid({ keys, row, column, onPress }: Props) {
  return (
    <div id="rows" className={styles.rows}>
      {keys.map((line, y) => (
        <div className={styles.row} key={y}>
          {line.map((value, x) => (
            <Key
              key={x}
              value={value}
              selected={y === row && x === column}
              onPress={() => onPress(y, x)}
            />
          ))}
        </div>
      ))}
    </div>
  );
}
