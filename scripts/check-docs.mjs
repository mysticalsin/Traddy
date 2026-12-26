// Checks the documents: every relative link, anchor, picture and named source file must exist, and the text keeps the
// house style. Usage: node scripts/check-docs.mjs
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const walk = (dir) => readdirSync(dir).flatMap((n) => (statSync(join(dir, n)).isDirectory() ? walk(join(dir, n)) : [join(dir, n)]));
const files = [...readdirSync(root).filter((n) => n.endsWith(".md")).map((n) => join(root, n)), ...walk(join(root, "docs")).filter((f) => f.endsWith(".md"))];

/** The address GitHub gives a heading. */
const slug = (h) => h.toLowerCase().replace(/<[^>]+>/g, "").replace(/\[([^\]]*)\]\([^)]*\)/g, "$1").replace(/[^\p{L}\p{N}\s_-]/gu, "").trim().replace(/\s/g, "-");
const plain = (text) => text.replace(/^```[\s\S]*?^```/gm, (m) => m.replace(/[^\n]/g, " "));
const anchors = (file) => {
  const seen = new Map();
  return new Set(
    [...plain(readFileSync(file, "utf8")).matchAll(/^#{1,6} +(.+?) *#*$/gm)].map(([, h]) => {
      const s = slug(h);
      const n = seen.get(s) ?? 0;
      seen.set(s, n + 1);
      return n ? `${s}-${n}` : s;
    }),
  );
};

const wrong = [];
for (const file of files) {
  const whole = readFileSync(file, "utf8");
  const text = plain(whole);
  const say = (at, what) => wrong.push(`${relative(root, file)}:${text.slice(0, at).split("\n").length} ${what}`);
  for (const m of text.matchAll(/\]\(([^)\s]+)(?: "[^"]*")?\)|(?:src|href)="([^"]+)"/g)) {
    const link = m[1] ?? m[2];
    if (/^[a-z]+:/i.test(link)) continue;
    const [path, anchor] = link.split("#");
    const target = path ? resolve(dirname(file), decodeURIComponent(path)) : file;
    if (!existsSync(target)) say(m.index, `leads nowhere: ${link}`);
    else if (anchor && target.endsWith(".md") && !anchors(target).has(anchor)) say(m.index, `no such heading: ${link}`);
  }
  // Source files are named by their path from the top of the repository.
  for (const m of text.matchAll(/`((?:crates|ui|scripts|docs|e2e)\/[\w./-]+\.\w+)(?::\d+)?`/g)) if (!existsSync(join(root, m[1])) && !m[1].startsWith("ui/dist")) say(m.index, `no such file: ${m[1]}`);
  for (const m of text.matchAll(/[\u2014\u2013]/g)) say(m.index, "a long dash; write a comma, a full stop or \"to\"");
}
for (const w of wrong) console.log(w);
console.log(`${files.length} documents, ${wrong.length} to repair`);
process.exit(wrong.length ? 1 : 0);
