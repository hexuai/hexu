import { lstatSync, readdirSync } from "node:fs";
import { extname, join } from "node:path";

// Match the local gallery formats and limits in hexu-ui's plugins/inspection.rs.
async function checkImage(root: string, path: unknown) {
  if (typeof path !== "string" || /[:\\?#]/.test(path) || !/\.(png|jpe?g|webp|gif)$/i.test(path)) {
    throw new Error(`Expected a relative image path, got ${JSON.stringify(path)}`);
  }
  let file = root;
  for (const part of path.split("/")) {
    if (!part || part === "..") throw new Error(`Invalid path: ${path}`);
    file = join(file, part);
    if (lstatSync(file).isSymbolicLink()) throw new Error(`Cannot bundle a symbolic link: ${file}`);
  }
  const stat = lstatSync(file);
  if (!stat.isFile() || !stat.size || stat.size > 12 * 1024 * 1024) {
    throw new Error(`${path} must be a non-empty file of at most 12 MiB`);
  }

  const bytes = await Bun.file(file).bytes();
  // Some decoders tolerate a missing PNG end chunk.
  const pngEnd = Buffer.from("0000000049454e44ae426082", "hex");
  if (/\.png$/i.test(path) && !pngEnd.equals(bytes.subarray(-pngEnd.length))) {
    throw new Error(`Missing PNG end chunk in ${path}`);
  }
  const image = new Bun.Image(bytes);
  const { format, width, height } = await image.metadata();
  const expected = extname(path).slice(1).toLowerCase().replace(/^jpg$/, "jpeg");
  if (format !== expected || width < 1 || height < 1 || width > 8192 || height > 8192) {
    throw new Error(`Invalid format or dimensions for ${path}: ${format} ${width}x${height}`);
  }
  // Decode the pixels too. A truncated file can still have a valid header.
  await image.resize(1, 1).png().bytes();
}

let plugins = 0;
let images = 0;
for (const entry of readdirSync("plugins", { withFileTypes: true })) {
  if (!entry.isDirectory() || entry.name.startsWith(".")) continue;
  const root = join("plugins", entry.name);
  let source = join(root, "paseo-plugin.json");
  try {
    const { media } = await Bun.file(source).json();
    if (!Array.isArray(media) || !media.length) throw new Error("Expected a non-empty media array");
    for (const path of media) {
      source = `${root}/${path}`;
      await checkImage(root, path);
      images++;
    }
    plugins++;
  } catch (error) {
    console.error(`${source}: ${error instanceof Error ? error.message : error}`);
    process.exitCode = 1;
  }
}
if (!plugins && !process.exitCode) throw new Error("No plugins found");
if (!process.exitCode) console.log(`Verified ${images} images for ${plugins} plugins`);
