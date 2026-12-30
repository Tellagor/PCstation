import { build, transform } from "esbuild";
import { mkdir, readFile, writeFile } from "node:fs/promises";

// Keep the SVG DOM available for CSS and the startup animation.
// The control center also needs a self-contained URL for its image preview.
const svgIcons = {
  name: "svg-icons",
  setup(builder) {
    builder.onLoad({ filter: /\.svg$/ }, async ({ path, suffix }) => {
      const source = await readFile(path, "utf8");
      if (suffix === "?url") return { contents: source, loader: "dataurl" };
      const jsx = source
        .replace(/<svg\b/, "<svg {...props}")
        .replace(
          /\b(stroke|stop|fill)-([a-z]+)=/g,
          (_, prefix, attr) =>
            prefix + attr[0].toUpperCase() + attr.slice(1) + "=",
        );
      return {
        contents: `export default function Icon(props) { return (${jsx}); }`,
        loader: "jsx",
      };
    });
  },
};

await mkdir("dist", { recursive: true });
for (const page of ["tv", "center"]) {
  const result = await build({
    entryPoints: ["src/app/" + page + ".tsx"],
    tsconfig: "tsconfig.json",
    bundle: true,
    plugins: [svgIcons],
    jsx: "automatic",
    write: false,
    outdir: "dist",
    minify: true,
    target: "es2022",
    define: { "process.env.NODE_ENV": '"production"' },
  });
  const asset = (ext) =>
    result.outputFiles.find((file) => file.path.endsWith(ext)).text;
  const html =
    '<!doctype html><html lang="ru"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><title>PCstation' +
    (page === "tv" ? " · ТВ" : "") +
    "</title><style>" +
    asset(".css") +
    '</style></head><body><div id="root"></div><script>' +
    asset(".js") +
    "</script></body></html>";
  await writeFile("dist/" + page + ".html", html);
}
// These scripts run in the separate remote browser WebView.
for (const name of ["page", "pointer", "music", "music-volume"]) {
  const source = await readFile("src/features/browser/" + name + ".ts", "utf8");
  const { code } = await transform(source, { loader: "ts", target: "es2022" });
  await writeFile(
    "dist/" + name + ".js",
    name === "page" || name === "music" ? code.trim().replace(/;$/, "") : code,
  );
}
