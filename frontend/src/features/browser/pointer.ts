(() => {
  // Web content can only request the field keyboard. No launcher commands are exposed.
  const request = window.ipc?.postMessage.bind(window.ipc);
  document.addEventListener(
    "click",
    (event) => {
      if (!event.isTrusted) return;
      const field = event
        .composedPath()
        .find(
          (node) =>
            node instanceof HTMLElement &&
            (node.isContentEditable ||
              node.matches(
                "textarea,input:not([type]),input:is([type=text],[type=email],[type=search],[type=tel],[type=password],[type=url],[type=number])",
              )),
        ) as HTMLInputElement | undefined;
      if (field && !field.readOnly && !field.disabled) {
        request?.("edit");
        setTimeout(() => field.scrollIntoView({ block: "center" }), 180);
      }
    },
    true,
  );
  let dot: HTMLDivElement | undefined;
  document.addEventListener(
    "mousemove",
    (e) => {
      if (!dot?.isConnected) {
        dot = document.createElement("div");
        dot.id = "pcstation-pointer";
        dot.style.cssText =
          "all:initial;position:fixed;pointer-events:none!important;z-index:2147483647;width:16px;height:16px;background:#ffffffbb;border:2px solid #fff;box-shadow:0 0 0 2px #14253f,0 2px 9px #000b;border-radius:100%;transition:opacity .15s";
        document.documentElement.append(dot);
      }
      dot.style.left = e.clientX - 10 + "px";
      dot.style.top = e.clientY - 10 + "px";
      dot.style.opacity = "1";
    },
    true,
  );
})();
