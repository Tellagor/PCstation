import styles from "./Options.module.css";
import { Button } from "@/shared/ui";
import { StorageSummary } from "./StorageSummary";
import { GuidePage } from "./GuidePage";
import type { Action, Row } from "@/widgets/sidebar/model/types";

type Controls = {
  position: number;
  onSelect: (index: number) => void;
  onAdjust: (action: Action, step: number) => void;
};

function StepArrow({
  step,
  onStep,
}: {
  step: number;
  onStep: (step: number) => void;
}) {
  return (
    <small
      onClick={(event) => {
        event.stopPropagation();
        onStep(step);
      }}
    >
      {step < 0 ? "‹" : "›"}
    </small>
  );
}

function OptionButton({
  action,
  position,
  onSelect,
  onAdjust,
}: Controls & { action: Action }) {
  const { index, src, label, value, adjust } = action;
  const step = (direction: number) => onAdjust(action, direction);
  return (
    <Button
      data-current={index === position ? "" : undefined}
      onClick={() => onSelect(index)}
    >
      {src && <img src={src} alt="" />}
      <span>{label}</span>
      {adjust && <StepArrow step={-1} onStep={step} />}
      {value && <small>{value}</small>}
      {adjust && <StepArrow step={1} onStep={step} />}
    </Button>
  );
}

export function Options({ rows, ...controls }: Controls & { rows: Row[] }) {
  return (
    <div id="options" className={styles.options}>
      {rows.map((row, i) => {
        switch (row.kind) {
          case "guide":
            return <GuidePage key={row.page + "-guide"} page={row.page} />;
          case "caption":
            return (
              <div key={i} className={styles.caption}>
                {row.text}
              </div>
            );
          case "storage":
            return <StorageSummary key={i} sizes={row.sizes} />;
          case "action":
            return <OptionButton key={i} action={row} {...controls} />;
        }
      })}
    </div>
  );
}
