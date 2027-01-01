import { execFileSync } from "node:child_process";
import { existsSync, statSync } from "node:fs";
import { dirname, resolve } from "node:path";

function withoutCode(markdown: string) {
  return markdown.replace(/^([ 	]*)(`{3,}|~{3,}).*\n[\s\S]*?^\1\2[ 	]*$/gm, "");
}

function headingId(heading: string) {
  return heading.trim().toLowerCase().replace(/[^\p{L}\p{N}\s_-]/gu, "").replace(/ /g, "-");
}

const files = process.argv.slice(2);
if (!files.length) {
  const tracked = execFileSync("git", ["ls-files", "-z", "*.md"], { encoding: "utf8" });
  files.push(...tracked.split("\0").filter(Boolean));
}

let failures = 0;
const headings = new Map<string, Set<string>>();
for (const file of files) {
  const markdown = withoutCode(await Bun.file(file).text());
  for (const link of markdown.matchAll(/\]\((?:<([^>]+)>|([^\s)]+))\)/g)) {
    const target = link[1] ?? link[2];
    if (/^(?:[a-z][a-z0-9+.-]*:|\/\/)/i.test(target)) continue;
    const [path, fragment] = target.split("#", 2);
    const destination = path ? resolve(dirname(file), decodeURIComponent(path)) : resolve(file);
    let problem = "";
    if (!existsSync(destination)) problem = "missing path";
    else if (fragment && destination.endsWith(".md") && statSync(destination).isFile()) {
      let ids = headings.get(destination);
      if (!ids) {
        const contents = withoutCode(await Bun.file(destination).text());
        ids = new Set(Array.from(contents.matchAll(/^#{1,6} +(.+?) *#*$/gm), (match) => headingId(match[1])));
        headings.set(destination, ids);
      }
      if (!ids.has(decodeURIComponent(fragment))) problem = "missing heading";
    }
    if (problem) {
      console.error(file + ": " + problem + " in " + target);
      failures++;
    }
  }
}
if (failures) process.exitCode = 1;
else console.log("Documentation links checked in " + files.length + " files");
