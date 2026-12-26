// Writes docs/reference/API.md and docs/reference/TYPES.md from the source: the method table in crates/app/src/rpc.rs, the
// generated types in ui/src/api/types, and the descriptions of single choices in crates/domain/src.
//
//   node scripts/api-docs.mjs            writes both files
//   node scripts/api-docs.mjs --check    changes nothing, and fails when they are out of date
import { existsSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const read = (...path) => readFileSync(join(root, ...path), "utf8");
const sources = (dir) => readdirSync(join(root, dir), { recursive: true }).filter((f) => f.endsWith(".rs")).map((f) => read(dir, f));

/* ---------- the types, as TypeScript sees them ---------- */

/** Splits at a separator that is not inside brackets, quotes or comments. */
function split(text, separator) {
  const parts = [];
  let depth = 0;
  let start = 0;
  for (let i = 0; i < text.length; i++) {
    if (text.startsWith("/*", i)) i = text.indexOf("*/", i) + 1;
    else if (text[i] === '"') i = text.indexOf('"', i + 1);
    else if ("{[(<".includes(text[i])) depth++;
    else if ("}])>".includes(text[i])) depth--;
    else if (depth === 0 && text.startsWith(separator, i)) {
      parts.push(text.slice(start, i));
      start = i + separator.length;
    }
  }
  parts.push(text.slice(start));
  return parts.map((p) => p.trim()).filter(Boolean);
}
const comment = (text) => text.replace(/^\/\*\*|\*\/$/g, "").split("\n").map((l) => l.replace(/^\s*\*? ?/, "").trim()).filter(Boolean).join(" ");

/** `{ a: string, b?: number | null }` as a list of fields. */
function fields(body) {
  return split(body.trim().slice(1, -1), ",").map((part) => {
    const m = part.match(/^(\/\*\*[\s\S]*?\*\/)?\s*"?([\w$]+)"?(\?)?\s*:\s*([\s\S]+)$/);
    if (!m) throw new Error(`cannot read the field: ${part}`);
    return { name: m[2], optional: Boolean(m[3]), type: m[4].replace(/\s+/g, " ").trim(), doc: comment(m[1] ?? "") };
  });
}

const types = new Map();
for (const file of readdirSync(join(root, "ui/src/api/types")).filter((f) => f.endsWith(".ts") && f !== "index.ts").sort()) {
  const m = read("ui/src/api/types", file).match(/(\/\*\*[\s\S]*?\*\/)?\s*export type (\w+)(?:<[^>]+>)? = ([\s\S]+);\s*$/);
  if (m) types.set(m[2], { doc: comment(m[1] ?? ""), body: m[3].trim() });
}

/* ---------- what each choice of an enum means, which TypeScript does not carry ---------- */

const snake = (name) => name.replace(/([a-z0-9])([A-Z])/g, "$1_$2").toLowerCase();
const choices = new Map();
for (const text of [...sources("crates/domain/src"), ...sources("crates/app/src")]) {
  for (const m of text.matchAll(/pub enum (\w+)\s*\{/g)) {
    let depth = 1;
    let end = m.index + m[0].length;
    for (; depth > 0; end++) depth += text[end] === "{" ? 1 : text[end] === "}" ? -1 : 0;
    const body = text.slice(m.index + m[0].length, end - 1);
    const found = new Map();
    let doc = [];
    let rename = null;
    let inside = 0;
    for (const line of body.split(/\n|(?<=[},])\s*(?=[A-Z/#])/)) {
      const l = line.trim();
      if (inside === 0 && l.startsWith("///")) doc.push(l.slice(3).trim());
      else if (inside === 0 && l.startsWith("#[")) rename = l.match(/rename = "([^"]+)"/)?.[1] ?? rename;
      else if (inside === 0 && /^[A-Z]\w*/.test(l)) {
        const name = l.match(/^\w+/)[0];
        found.set(rename ?? snake(name), doc.join(" "));
        found.set(name, doc.join(" "));
        [doc, rename] = [[], null];
      }
      inside += (l.match(/\{/g) ?? []).length - (l.match(/\}/g) ?? []).length;
    }
    choices.set(m[1], found);
  }
}

/* ---------- text ---------- */

const cell = (text) => text.replace(/\|/g, "\\|").replace(/\s+/g, " ").trim();
/** A type in words where words are shorter, with links to the page of types. */
function show(type, page) {
  const words = type.replace(/ \| null$/, "").replace(/Array<(.+)>$/, "list of $1").replace(/^Record<string, (.+)>$/, "map from text to $1");
  if (/^(string|number|boolean)$/.test(words)) return { string: "text", number: "number", boolean: "true or false" }[words];
  if (/^("[^"]*")( \| "[^"]*")*$/.test(words)) return words.split(" | ").map((w) => `\`${w}\``).join(", ");
  return cell(words)
    .replace(/\bstring\b/g, "text")
    .replace(/\bboolean\b/g, "true or false")
    .replace(/\b([A-Z]\w+)\b/g, (name) => (types.has(name) ? `[${name}](${page}#${name.toLowerCase()})` : name));
}
const table = (list, page) => [
  "| Field | Type | Meaning |",
  "|---|---|---|",
  ...list.map((f) => `| \`${f.name}\`${f.optional || / \| null$/.test(f.type) ? " (optional)" : ""} | ${show(f.type, page)} | ${cell(f.doc)} |`),
];

/** One type, whatever its form: fields, a list of words, a choice between forms, or another name for a type. */
function describe(name, page) {
  const { body } = types.get(name);
  const meaning = choices.get(name) ?? new Map();
  const forms = split(body, "|");
  if (forms.length === 1 && body.startsWith("{")) return body.replace(/\s/g, "") === "{}" ? ["No fields."] : table(fields(body), page);
  if (forms.every((f) => /^"[^"]*"$/.test(f))) {
    const words = forms.map((f) => f.slice(1, -1));
    return ["| Value | Meaning |", "|---|---|", ...words.map((w) => `| \`${w}\` | ${cell(meaning.get(w) ?? "")} |`)];
  }
  if (forms.every((f) => f.startsWith("{"))) {
    const rows = [];
    for (const form of forms) {
      const [tag, ...rest] = fields(form);
      const word = tag.type.replace(/"/g, "");
      const parts = rest.map((f) => `\`${f.name}\`${f.optional ? " (optional)" : ""}: ${show(f.type, page)}${f.doc ? `, ${cell(f.doc)}` : ""}`);
      rows.push(`| \`${word}\` | ${cell(meaning.get(word) ?? "")} | ${parts.join("<br>")} |`);
    }
    return [`One of these forms, told apart by \`${fields(forms[0])[0].name}\`:`, "", "| Form | Meaning | Fields |", "|---|---|---|", ...rows];
  }
  return [`${show(body, page)}.`];
}

/* ---------- the methods ---------- */

const rows = [...read("crates/app/src/rpc.rs").matchAll(/^ {4}"([\w.]+)" (Read|Suggest|Person) (\S+) => (.+?), [\w:]+, "((?:[^"\\]|\\.)*)";$/gm)];
const methods = rows.map(([, name, access, params, result, doc]) => ({ name, access, params, result: result.replace(/Vec<(.+)>/, "Array<$1>"), doc: doc.replace(/\\"/g, '"') }));
const GROUPS = {
  system: "Status, safety and backup",
  settings: "Preferences",
  instruments: "Instruments",
  data: "Price data",
  market: "Market state",
  feed: "Live file",
  session: "Paper sessions and orders",
  forward: "Forward test with alerts",
  strategy: "Strategies",
  research: "Experiments",
  news: "News",
  journal: "Journal",
  coach: "Coach and practice",
  accounts: "Funded accounts",
  library: "Library and rule cards",
  memory: "Memory",
  swarm: "Reviewers",
};
const groups = [...new Set(methods.map((m) => m.name.split(".")[0]))];
for (const g of groups) if (!GROUPS[g]) throw new Error(`give the group "${g}" a title in scripts/api-docs.mjs`);
const MAKER = "<!-- Made by scripts/api-docs.mjs from the source. Do not edit by hand. -->";

const count = (access) => methods.filter((m) => m.access === access).length;
const api = [
  "# Every method",
  "",
  MAKER,
  "",
  `The interface, the command line and the agent tools all use the same ${methods.length} methods. This page lists each one with what it`,
  "takes and what it answers. The data types behind the links are on [their own page](TYPES.md). How a request is sent over HTTP, with",
  "headers, sizes and an example, is described in [Commands](COMMANDS.md#calling-it-from-a-program).",
  "",
  "```bash",
  "traddy call system.status",
  "```",
  "",
  "```bash",
  `traddy call market.state '{"dataset_id": "sample-xauusd"}'`,
  "```",
  "",
  "**Who may call it.** The method table decides, and the application core enforces it for every host.",
  "",
  "| Word | Who | Methods |",
  "|---|---|---|",
  `| Read | Everyone, agent tools included. Changes nothing that you can see | ${count("Read")} |`,
  `| Suggest | Everyone. Stores something marked as a suggestion, which acts on nothing by itself | ${count("Suggest")} |`,
  `| Person | Only you, from the interface or your own command line. Agent tools are refused | ${count("Person")} |`,
  "",
  "**Units.** Fields that end in `_micros` are millionths of a currency unit, `_ticks` are the smallest price steps of the",
  "instrument, `_ms` and fields called `at`, `from` or `to` are milliseconds, counted in UTC from 1 January 1970 when they name an",
  "instant. Prices without an ending are ordinary decimal numbers.",
  "",
  "**Errors.** A refused request changes nothing. Its answer carries a code, a sentence, and often a hint about what to do. The codes",
  "are on the page of types under [ApiError](TYPES.md#apierror).",
  "",
  ...groups.map((g) => `- [${GROUPS[g]}](#${GROUPS[g].toLowerCase().replace(/,/g, "").replace(/ /g, "-")}) (${methods.filter((m) => m.name.startsWith(`${g}.`)).length})`),
];
for (const g of groups) {
  api.push("", `## ${GROUPS[g]}`);
  for (const m of methods.filter((x) => x.name.startsWith(`${g}.`))) {
    api.push("", `### ${m.name}`, "", `${m.doc} **${m.access}.**`, "");
    const params = types.get(m.params);
    if (!params) throw new Error(`no type file for ${m.params}`);
    if (params.body.replace(/\s/g, "") === "{}" || m.params === "Empty") api.push("Takes nothing.");
    else if (params.body.startsWith("{") && split(params.body, "|").length === 1) api.push(...table(fields(params.body), "TYPES.md"));
    else api.push(`Takes ${show(m.params, "TYPES.md")}.`);
    api.push("", m.result === "Empty" ? "Answers with nothing but success." : `Answers with ${show(m.result, "TYPES.md")}.`);
  }
}

const usedBy = new Map([...types.keys()].map((n) => [n, []]));
for (const m of methods) for (const n of `${m.params} ${m.result}`.match(/\w+/g)) usedBy.get(n)?.push(m.name);
const link = (n) => `[${n}](API.md#${n.replace(/\./g, "")})`;
const shown = [...types.keys()].filter((n) => n !== "Empty").sort((a, b) => a.localeCompare(b, "en"));
const undescribed = shown.filter((n) => !types.get(n).doc);
const page = [
  "# Every data type",
  "",
  MAKER,
  "",
  `The ${shown.length} types that requests and answers are made of, in alphabetical order. They are defined in \`crates/domain/src\` and`,
  "`crates/app/src/params.rs`; the interface uses TypeScript made from the same source. [Every method](API.md) links here.",
  "An optional field may be left out of a request, and is missing or `null` in an answer when there is nothing to say.",
];
for (const n of shown) {
  page.push("", `### ${n}`, "");
  if (types.get(n).doc) page.push(types.get(n).doc, "");
  page.push(...describe(n, ""));
  const users = [...new Set(usedBy.get(n))];
  if (users.length) page.push("", `Used by ${users.slice(0, 6).map(link).join(", ")}${users.length > 6 ? ` and ${users.length - 6} more` : ""}.`);
}

/* ---------- write or compare ---------- */

const check = process.argv.includes("--check");
let old = 0;
for (const [file, lines] of [["API.md", api], ["TYPES.md", page]]) {
  const path = join(root, "docs/reference", file);
  const text = `${lines.join("\n")}\n`;
  if (check) {
    if (!existsSync(path) || readFileSync(path, "utf8") !== text) {
      old++;
      console.log(`docs/reference/${file} is out of date. Run: node scripts/api-docs.mjs`);
    }
  } else writeFileSync(path, text);
}
const all = shown.flatMap((n) => (types.get(n).body.startsWith("{") && split(types.get(n).body, "|").length === 1 && types.get(n).body.length > 3 ? fields(types.get(n).body) : []));
console.log(`${methods.length} methods, ${shown.length} types (${undescribed.length} without a description), ${all.length} fields (${all.filter((f) => !f.doc).length} without a description)`);
process.exit(old ? 1 : 0);
