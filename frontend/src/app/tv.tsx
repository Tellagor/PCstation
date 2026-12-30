import "@/shared/tokens.css";
import "@/shared/common.css";
import "@/shared/tv.css";
import { createRoot } from "react-dom/client";
import { flushSync } from "react-dom";
import { createTV } from "@/pages/tv";
import { el } from "@/shared/bridge";
const root = createRoot(el("root"));
function redraw() {
  flushSync(() => root.render(<tv.View />));
}
const tv = createTV(redraw);
redraw();
tv.connect();
