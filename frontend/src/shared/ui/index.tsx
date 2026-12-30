import BrandIcon from "@/shared/assets/icons/brand.svg";
import type { ComponentProps, ReactNode } from "react";

export function Button({
  type = "button",
  ...props
}: ComponentProps<"button">) {
  return <button type={type} {...props} />;
}

export function Brand({ className }: { className: string }) {
  return (
    <div className={className}>
      <BrandIcon />
      PCstation
    </div>
  );
}

export function Field({
  label,
  children,
}: {
  label: string;
  children: ReactNode;
}) {
  return (
    <label>
      <span>{label}</span>
      {children}
    </label>
  );
}

export function ImagePicker(
  props: Omit<ComponentProps<"input">, "type" | "accept">,
) {
  return <input {...props} hidden type="file" accept="image/*" />;
}
