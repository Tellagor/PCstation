import "@/shared/tokens.css";
import "@/shared/common.css";
import "@/shared/center.css";
import { createRoot } from "react-dom/client";
import { flushSync } from "react-dom";
import { Center } from "@/pages/center";
import { el, send, type CenterState, type Artwork } from "@/shared/bridge";
const root = createRoot(el("root"));
let state: CenterState | undefined;
let artwork: Artwork = [];
function render() {
  if (state)
    flushSync(() => root.render(<Center state={state!} artwork={artwork} />));
}
window.setState = (next: CenterState) => {
  const firstRender = !state;
  state = next;
  render();
  if (firstRender) send("mounted");
};
window.setArtwork = (items) => {
  artwork = items;
  render();
};
window.clearGameForm = () => el<HTMLFormElement>("gameForm").reset();
send("ready");
