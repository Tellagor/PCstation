declare module "*.svg" {
  import type { FC, SVGProps } from "react";
  const Icon: FC<SVGProps<SVGSVGElement>>;
  export default Icon;
}

declare module "*.svg?url" {
  const url: string;
  export default url;
}
