import { guide } from "@/widgets/sidebar/model/guide";
import styles from "./GuidePage.module.css";

export function GuidePage({ page }: { page: number }) {
  const { title, items } = guide[page];
  return (
    <dl className={styles.guide} aria-label={title} aria-live="polite">
      {items.map(([label, description]) => (
        <div key={label}>
          <dt>{label}</dt>
          <dd>{description}</dd>
        </div>
      ))}
    </dl>
  );
}
