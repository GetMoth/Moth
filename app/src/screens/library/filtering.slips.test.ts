import { describe, expect, it } from "vitest";
import { matchesQuery, slips } from "./filtering";
import parity from "../../../../moth-core/testdata/text_parity.json";

function oldSlips(a: string[], b: string[]): number {
  const rows = Array.from({ length: a.length + 1 }, (_, i) => Array.from({ length: b.length + 1 }, (_, j) => (i === 0 ? j : j === 0 ? i : 0)));
  for (let i = 1; i <= a.length; i++) {
    for (let j = 1; j <= b.length; j++) {
      let best = Math.min(rows[i - 1]![j]! + 1, rows[i]![j - 1]! + 1, rows[i - 1]![j - 1]! + (a[i - 1] === b[j - 1] ? 0 : 1));
      if (i > 1 && j > 1 && a[i - 1] === b[j - 2] && a[i - 2] === b[j - 1]) best = Math.min(best, rows[i - 2]![j - 2]! + 1);
      rows[i]![j] = best;
    }
  }
  return rows[a.length]![b.length]!;
}

let seed = 12345;
const rand = () => {
  seed = (seed * 1664525 + 1013904223) >>> 0;
  return seed / 2 ** 32;
};
const alphabet = ["a", "b", "c", "d", "é", "ß", "日", "😀", "1"];
const word = (n: number) => Array.from({ length: n }, () => alphabet[Math.floor(rand() * alphabet.length)]!);

describe("slips", () => {
  it("agrees with the full table for every distance up to the limit", () => {
    for (let n = 0; n < 4000; n++) {
      const a = word(Math.floor(rand() * 12));
      const b = rand() < 0.5 ? word(Math.floor(rand() * 12)) : [...a.slice(0, Math.floor(rand() * a.length)), ...word(Math.floor(rand() * 3))];
      const max = rand() < 0.5 ? 1 : 2;
      const old = oldSlips(a, b);
      const got = slips(a, b, max);
      expect(got <= max).toBe(old <= max);
      if (old <= max) expect(got).toBe(old);
    }
  });

  it("handles empty, equal, unicode and transposed words", () => {
    expect(slips([], [], 1)).toBe(0);
    expect(slips(["a"], [], 1)).toBe(1);
    expect(slips(Array.from("café"), Array.from("café"), 2)).toBe(0);
    expect(slips(Array.from("日本語"), Array.from("日本"), 2)).toBe(1);
    expect(slips(Array.from("zelda"), Array.from("zelad"), 1)).toBe(1);
  });

  it("rejects early when the lengths differ by more than the limit", () => {
    expect(slips(Array.from("abcd"), Array.from("abcdef"), 1)).toBeGreaterThan(1);
    expect(slips(Array.from("abcd"), Array.from("abcde"), 1)).toBe(1);
    expect(slips(Array.from("abcdefgh"), Array.from("abcdefghijk"), 2)).toBeGreaterThan(2);
    expect(slips(Array.from("abcdefgh"), Array.from("abcdefghij"), 2)).toBe(2);
  });

  it("keeps the shared text parity cases", () => {
    for (const [haystack, query, want] of parity.search) expect(matchesQuery(haystack as string, query as string)).toBe(want);
  });
});
