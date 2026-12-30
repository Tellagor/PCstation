export type Action = {
  kind: "action";
  index: number;
  label: string;
  activate: () => void;
  value: string;
  adjust: ((step: number) => void) | null;
  src: string | null;
};
export type Row =
  | Action
  | { kind: "caption"; text: string }
  | { kind: "guide"; page: number }
  | { kind: "storage"; sizes: number[] };
