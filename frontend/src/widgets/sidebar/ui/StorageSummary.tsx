import styles from "./StorageSummary.module.css";
const names = [
  "Обложки, обои и настройки",
  "Браузер",
  "Интерфейс",
  "Профиль AC II",
  "Другие данные",
];
const colors = ["#8dcfff", "#afa4ff", "#6ae1d2", "#ffbc82", "#899fbe"];

function formatSize(bytes: number) {
  if (bytes < 1048576) return Math.ceil(bytes / 1024) + " КБ";
  if (bytes < 1073741824) return (bytes / 1048576).toFixed(1) + " МБ";
  return (bytes / 1073741824).toFixed(2) + " ГБ";
}
export function StorageSummary({ sizes }: { sizes: number[] }) {
  const total = sizes.reduce((sum, amount) => sum + amount, 0);
  const items = sizes
    .map((amount, i) => ({ amount, label: names[i], color: colors[i] }))
    .filter((item) => item.amount > 0);
  return (
    <>
      <div className={styles.total}>{formatSize(total)}</div>
      <div className={styles.meter}>
        {items.map(({ label, amount, color }) => (
          <div key={label} style={{ flex: amount, background: color }} />
        ))}
      </div>
      {items.map(({ label, amount, color }) => (
        <div key={label} className={styles.stat}>
          <i style={{ background: color }} />
          <span>{label}</span>
          <b>{formatSize(amount)}</b>
        </div>
      ))}
    </>
  );
}
