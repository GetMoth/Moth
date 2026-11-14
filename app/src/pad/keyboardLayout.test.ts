import { describe, expect, it } from "vitest";
import { COLUMNS, ROWS, applyKey, find, stepKey, type KeyDef } from "./keyboardLayout";

const key = (id: string): KeyDef => ROWS.flat().find((k) => k.id === id)!;
const at = (id: string) => find(id)!;
const idAt = (p: { row: number; col: number }) => ROWS[p.row]![p.col]!.id;

describe("layout", () => {
  it("has digits, three letter rows and a row of Space, Delete, Clear and Show results, every row ten columns wide", () => {
    expect(ROWS.map((r) => r.map((k) => k.id).join(" "))).toEqual(["1 2 3 4 5 6 7 8 9 0", "q w e r t y u i o p", "a s d f g h j k l '", "z x c v b n m , . -", "space delete clear submit"]);
    for (const row of ROWS) expect(row.reduce((n, k) => n + k.span, 0)).toBe(COLUMNS);
  });
});

describe("applyKey", () => {
  it("types characters, deletes one at a time and clears", () => {
    expect(applyKey("hol", key("l"))).toBe("holl");
    expect(applyKey("holl", key("delete"))).toBe("hol");
    expect(applyKey("", key("delete"))).toBe("");
    expect(applyKey("holl", key("clear"))).toBe("");
    expect(applyKey("holl", key("submit"))).toBe("holl");
  });

  it("never starts with a space or doubles one", () => {
    expect(applyKey("", key("space"))).toBe("");
    expect(applyKey("hollow", key("space"))).toBe("hollow ");
    expect(applyKey("hollow ", key("space"))).toBe("hollow ");
  });

  it("deletes a whole character, not half of a pair", () => {
    expect(applyKey("a😀", key("delete"))).toBe("a");
  });
});

describe("stepKey", () => {
  it("moves along a row and stops at its ends", () => {
    expect(idAt(stepKey(at("q"), [1, 0]))).toBe("w");
    expect(idAt(stepKey(at("q"), [-1, 0]))).toBe("q");
    expect(idAt(stepKey(at("p"), [1, 0]))).toBe("p");
    expect(idAt(stepKey(at("submit"), [1, 0]))).toBe("submit");
  });

  it("goes up and down by the middle of the key", () => {
    expect(idAt(stepKey(at("d"), [0, 1]))).toBe("c");
    expect(idAt(stepKey(at("c"), [0, 1]))).toBe("space");
    expect(idAt(stepKey(at("m"), [0, 1]))).toBe("clear");
    expect(idAt(stepKey(at("."), [0, 1]))).toBe("submit");
    expect(idAt(stepKey(at("-"), [0, 1]))).toBe("submit");
    expect(idAt(stepKey(at("space"), [0, -1]))).toBe("c");
    expect(idAt(stepKey(at("delete"), [0, -1]))).toBe("n");
    expect(idAt(stepKey(at("submit"), [0, -1]))).toBe("-");
  });

  it("stays on the top and bottom rows", () => {
    expect(stepKey(at("1"), [0, -1])).toEqual(at("1"));
    expect(stepKey(at("clear"), [0, 1])).toEqual(at("clear"));
  });
});
