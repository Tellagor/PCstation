import styles from "./Navigation.module.css";
import { Brand, Button } from "@/shared/ui";
import { sections } from "@/widgets/sidebar/model/sections";

export function Navigation({
  current,
  onOpen,
  onBack,
}: {
  current: number;
  onOpen: (index: number) => void;
  onBack: () => void;
}) {
  return (
    <div id="panelNav" className={styles.panelNav}>
      <Brand className={styles.panelBrand} />
      <nav id="sections" className={styles.sections}>
        {sections.map(([label, Icon], index) => (
          <Button
            key={label}
            data-current={current === index ? "" : undefined}
            onClick={() => onOpen(index)}
          >
            <Icon />
            <span>{label}</span>
          </Button>
        ))}
      </nav>
      <Button id="panelBack" className={styles.panelBack} onClick={onBack}>
        ‹　Назад
      </Button>
    </div>
  );
}
