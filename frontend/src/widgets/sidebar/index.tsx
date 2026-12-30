import styles from "./Sidebar.module.css";
import { FilePicker } from "@/features/artwork";
import { Button } from "@/shared/ui";
import { Options } from "./ui/Options";
import { Navigation } from "./ui/Navigation";
import { createSidebarModel } from "./model/createSidebarModel";

export { createSidebarModel };

export function Sidebar({
  model,
}: {
  model: ReturnType<typeof createSidebarModel>;
}) {
  const {
    home,
    active,
    expanded,
    section,
    title,
    rows,
    position,
    hint,
    open,
    close,
    back,
    adjustOption,
    openSection,
    selectOption,
  } = model.getViewProps();
  return (
    <>
      <Button
        id="panelTab"
        className={styles.panelTab}
        aria-label="Меню"
        hidden={!home}
        onClick={open}
      >
        ‹
      </Button>
      <div id="panelShade" className={styles.panelShade} onClick={close} />
      <aside
        id="panel"
        inert={!active || model.picker.active()}
        className={
          expanded ? `${styles.panel} ${styles.expanded}` : styles.panel
        }
        aria-label="Меню PCstation"
      >
        <Navigation current={section} onOpen={openSection} onBack={back} />
        <section id="detail" className={styles.detail} inert={!expanded}>
          <h2 id="panelTitle" className={styles.panelTitle}>
            {title}
          </h2>
          <Options
            rows={rows}
            position={position}
            onSelect={selectOption}
            onAdjust={adjustOption}
          />
          <div id="panelHint" className={styles.panelHint} role="status">
            {hint}
          </div>
        </section>
      </aside>
      <FilePicker picker={model.picker} />
    </>
  );
}
