import { $ } from "bun";

process.chdir(import.meta.dir);
const logo = await Bun.file("TurboPaseo.svg").text();

function render(size: number, css = "") {
  const source = Buffer.from(logo.replace("</svg>", `<style>${css}</style></svg>`));
  return $`rsvg-convert -w ${size} < ${source}`.arrayBuffer();
}

const compact = "#bolt {display:none} #compact {display:inline}";
for (const size of [16, 32, 48, 64, 128, 256, 512, 1024]) {
  const png = await render(size, size <= 32 ? compact : "");
  await Bun.write(`${size}x${size}/tpui.png`, png);
}
await Bun.write("../../../../docs/images/logo.png", Bun.file("1024x1024/tpui.png"));

const ios = await render(1024, "#bleed {display:inline}");
await Bun.write("../../mobile/ios/Assets.xcassets/AppIcon.appiconset/TPUI.png", ios);

const foreground = "#tile {display:none}";
const android = "../../mobile/android/src/main/res/drawable-xxxhdpi/tpui_foreground.png";
const bolt = await render(280, foreground);
await $`magick - -gravity center -background none -extent 432x432 -strip PNG32:${android} < ${bolt}`;

const mark = await render(232, foreground);
await $`magick -background none rotor.svg - -gravity center -extent 256x256 +append -strip PNG32:turbine.png < ${mark}`;
