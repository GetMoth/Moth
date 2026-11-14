import { describe, expect, it } from "vitest";
import { LETTERS, PAGE_ROWS, indexForLetter, letterOf, locate, pageJump, rowStart, shelfJump, slotOf, step, type NavRow } from "./shelfNav";

const keys = (p: string, n: number) => Array.from({ length: n }, (_, i) => `${p}${i}`);
const rows: NavRow[] = [
  { keys: keys("a", 9), columns: null },
  { keys: keys("b", 6), columns: null },
  { keys: keys("c", 4), columns: null },
  { keys: keys("g", 20), columns: 6 },
];
const none = () => 0;

describe("slots", () => {
  it("keeps focus in the second slot: the first item leads, every other has one before it", () => {
    expect([0, 1, 2, 5].map(rowStart)).toEqual([0, 0, 1, 4]);
    expect([0, 1, 2, 5].map(slotOf)).toEqual([0, 1, 1, 1]);
  });
});

describe("step along a shelf", () => {
  it("moves one item and stops at both ends", () => {
    expect(step(rows, { row: 0, index: 3 }, "right", none)).toEqual({ row: 0, index: 4 });
    expect(step(rows, { row: 0, index: 3 }, "left", none)).toEqual({ row: 0, index: 2 });
    expect(step(rows, { row: 0, index: 0 }, "left", none)).toBe("stay");
    expect(step(rows, { row: 0, index: 8 }, "right", none)).toBe("stay");
  });
});

describe("step between shelves", () => {
  it("lands on the same slot, counted from where the other shelf is scrolled to", () => {
    expect(step(rows, { row: 0, index: 5 }, "down", none)).toEqual({ row: 1, index: 1 });
    expect(step(rows, { row: 0, index: 0 }, "down", none)).toEqual({ row: 1, index: 0 });
    expect(step(rows, { row: 0, index: 5 }, "down", (r) => (r === 1 ? 3 : 0))).toEqual({ row: 1, index: 4 });
  });

  it("never lands past the end of a short shelf", () => {
    expect(step(rows, { row: 1, index: 5 }, "down", (r) => (r === 2 ? 3 : 0))).toEqual({ row: 2, index: 3 });
  });

  it("goes back up the way it came and leaves the page at the top", () => {
    expect(step(rows, { row: 2, index: 2 }, "up", none)).toEqual({ row: 1, index: 1 });
    expect(step(rows, { row: 0, index: 2 }, "up", none)).toBe("top");
  });
});

describe("step in the grid", () => {
  it("moves by columns, stays at a row edge and does not wrap", () => {
    expect(step(rows, { row: 3, index: 7 }, "down", none)).toEqual({ row: 3, index: 13 });
    expect(step(rows, { row: 3, index: 7 }, "up", none)).toEqual({ row: 3, index: 1 });
    expect(step(rows, { row: 3, index: 5 }, "right", none)).toBe("stay");
    expect(step(rows, { row: 3, index: 6 }, "left", none)).toBe("stay");
  });

  it("drops onto a short last row's last cover and then runs off the end", () => {
    expect(step(rows, { row: 3, index: 11 }, "down", none)).toEqual({ row: 3, index: 17 });
    expect(step(rows, { row: 3, index: 16 }, "down", none)).toEqual({ row: 3, index: 19 });
    expect(step(rows, { row: 3, index: 19 }, "down", none)).toBe("end");
  });

  it("goes up from the first grid row to the last shelf, and from the grid alone to the page top", () => {
    expect(step(rows, { row: 3, index: 4 }, "up", none)).toEqual({ row: 2, index: 1 });
    expect(step([rows[3]!], { row: 0, index: 4 }, "up", none)).toBe("top");
  });

  it("comes down from the last shelf into the grid's first row", () => {
    expect(step(rows, { row: 2, index: 3 }, "down", none)).toEqual({ row: 3, index: 1 });
    expect(step(rows, { row: 2, index: 0 }, "down", none)).toEqual({ row: 3, index: 0 });
  });
});

describe("jumps", () => {
  it("LT and RT move a whole shelf, on the same slot", () => {
    expect(shelfJump(rows, { row: 0, index: 4 }, 1, none)).toEqual({ row: 1, index: 1 });
    expect(shelfJump(rows, { row: 1, index: 4 }, -1, none)).toEqual({ row: 0, index: 1 });
    expect(shelfJump(rows, { row: 0, index: 4 }, -1, none)).toBeNull();
    expect(shelfJump(rows, { row: 3, index: 4 }, 1, none)).toBeNull();
  });

  it("in the grid they move a page, then hand over to the shelf above", () => {
    const wide: NavRow[] = [rows[2]!, { keys: keys("g", 60), columns: 6 }];
    expect(pageJump(wide, { row: 1, index: 8 }, 1, none)).toEqual({ row: 1, index: 8 + PAGE_ROWS * 6 });
    expect(pageJump(wide, { row: 1, index: 8 + PAGE_ROWS * 6 }, -1, none)).toEqual({ row: 1, index: 8 });
    expect(pageJump(wide, { row: 1, index: 8 }, -1, none)).toEqual({ row: 1, index: 2 });
    expect(pageJump(wide, { row: 1, index: 2 }, -1, none)).toEqual({ row: 0, index: 1 });
    expect(pageJump(wide, { row: 1, index: 45 }, 1, none)).toEqual({ row: 1, index: 59 });
    expect(pageJump(wide, { row: 1, index: 59 }, 1, none)).toBeNull();
  });
});

describe("locate", () => {
  it("finds a key's row and index", () => {
    expect(locate(rows, "b3")).toEqual({ row: 1, index: 3 });
    expect(locate(rows, "zz")).toBeNull();
    expect(locate(rows, null)).toBeNull();
  });
});

describe("A to Z strip", () => {
  it("files a game under its first letter, anything else under #", () => {
    expect(letterOf("hades")).toBe("H");
    expect(letterOf("  Tunic")).toBe("T");
    expect(letterOf("13 Sentinels")).toBe("#");
    expect(LETTERS).toHaveLength(26);
  });

  it("finds the first game at or after a letter in a sorted list", () => {
    const names = ["Animal Well", "Balatro", "Celeste", "Hades", "Tunic"];
    expect(indexForLetter(names, "C")).toBe(2);
    expect(indexForLetter(names, "D")).toBe(3);
    expect(indexForLetter(names, "Z")).toBe(4);
    expect(indexForLetter([], "A")).toBe(0);
  });
});
