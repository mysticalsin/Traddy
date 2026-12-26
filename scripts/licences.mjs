// Writes ui/public/licences.txt: the licence texts of the parts inside Traddy that others made. Their licences ask
// that the text travels with every copy, so each build carries this file and Preferences, About links to it.
//
//   node scripts/licences.mjs      after `npm ci` in ui, whenever a part or its version changes
//
// The parts are the ones Preferences, About lists. The texts come from the installed packages, word for word.
import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

process.chdir(join(dirname(fileURLToPath(import.meta.url)), ".."));
const list = readFileSync("ui/src/workspaces/preferences/licences.ts", "utf8");
const parts = [...list.matchAll(/name: "([^"]+)", version: "([^"]+)", licence: "([^"]+)", link: "([^"]+)"/g)];
const crates = JSON.parse(execFileSync("cargo", ["metadata", "--format-version", "1", "--locked"], { maxBuffer: 1 << 28 })).packages;

const texts = new Map(); // the text -> the parts it belongs to, so that a text used by many is written once
const without = [];
for (const [, name, version, licence, link] of parts) {
  const crate = crates.find((c) => c.name === name && c.version === version);
  const folder = crate ? dirname(crate.manifest_path) : `ui/node_modules/${name}`;
  let files = existsSync(folder) ? readdirSync(folder).filter((f) => /^(licen[cs]e|copying|notice)/i.test(f)) : [];
  // Where the maker leaves the choice, the MIT text is the one taken.
  if (licence.includes(" OR ") && files.some((f) => /mit/i.test(f))) files = files.filter((f) => /mit|third/i.test(f));
  const part = `${name} ${version} (${licence}) ${link}`;
  if (files.length === 0) without.push(part);
  for (const f of files) {
    const text = readFileSync(join(folder, f), "utf8").replaceAll("\r\n", "\n").trim();
    texts.set(text, [...(texts.get(text) ?? []), part]);
  }
}

const line = "=".repeat(100);
writeFileSync(
  "ui/public/licences.txt",
  `Parts of Traddy that others made, with their licences. Written by scripts/licences.mjs.

These came without a file of their own:
${without.map((p) => `  ${p}`).join("\n")}
  Rust standard library (MIT OR Apache-2.0) https://www.rust-lang.org, copyright The Rust Project contributors
SQLite is in the public domain. For the others marked MIT, the MIT text further down applies.
${[...texts].map(([text, of]) => `\n${line}\n${of.join("\n")}\n${line}\n\n${text}\n`).join("")}`,
);
console.log(`ui/public/licences.txt: ${parts.length} parts, ${texts.size} texts, ${without.length} without a file of their own.`);
