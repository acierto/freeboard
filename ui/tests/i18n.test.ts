import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";

const src = join(import.meta.dirname, "../src");
const read = (l: string): Record<string, string> => JSON.parse(readFileSync(join(src, `i18n/${l}.json`), "utf8"));
const holes = (s: string) => (s.match(/\{\w+\}/g) ?? []).sort().join();

test("every language has every text, with the same values to fill in", () => {
  const en = read("en");
  for (const l of ["nl", "de", "fr", "es"]) {
    const t = read(l);
    assert.deepEqual(Object.keys(t), Object.keys(en), l);
    for (const k in en) assert.equal(holes(t[k]), holes(en[k]), `${l} ${k}`);
  }
});

test("no text is left over", () => {
  const files = (d: string, ext: RegExp): string[] => readdirSync(d, { recursive: true, encoding: "utf8" }).filter((f) => ext.test(f)).map((f) => readFileSync(join(d, f), "utf8"));
  const code = [...files(src, /\.tsx?$/), ...files(join(src, "../../crates/core/src"), /\.rs$/), ...files(join(src, "../../app/src"), /\.rs$/)].join("\n");
  const built = /^(mode|state|exit|why|cat|line|nt)\./;
  const unused = Object.keys(read("en")).filter((k) => !built.test(k) && !code.includes(`"${k}"`));
  assert.deepEqual(unused, []);
});
