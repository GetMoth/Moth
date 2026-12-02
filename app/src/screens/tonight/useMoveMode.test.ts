import { describe, expect, it } from "vitest";
import type { UpNextItem } from "../../bindings/UpNextItem";
import { carry, inOrder } from "./useMoveMode";

const item = (appid: string, position: number) => ({ appid, position, name: appid }) as UpNextItem;

describe("carry", () => {
  const order = ["a", "b", "c", "d"];
  it("moves one place along", () => {
    expect(carry(order, "b", -1)).toEqual(["b", "a", "c", "d"]);
    expect(carry(order, "b", 1)).toEqual(["a", "c", "b", "d"]);
  });
  it("stops at both ends and for a game that is not there", () => {
    expect(carry(order, "a", -1)).toEqual(order);
    expect(carry(order, "d", 1)).toEqual(order);
    expect(carry(order, "z", 1)).toEqual(order);
  });
  it("never changes its input", () => {
    carry(order, "b", 1);
    expect(order).toEqual(["a", "b", "c", "d"]);
  });
});

describe("inOrder", () => {
  const items = [item("a", 1), item("b", 2), item("c", 3)];
  it("lists items in the carried order and numbers them again", () => {
    expect(inOrder(items, ["c", "a", "b"]).map((i) => [i.appid, i.position])).toEqual([["c", 1], ["a", 2], ["b", 3]]);
  });
  it("skips ids that left the queue and puts new items last", () => {
    expect(inOrder(items, ["x", "b"]).map((i) => i.appid)).toEqual(["b", "a", "c"]);
  });
  it("keeps the same objects when nothing moved", () => {
    expect(inOrder(items, ["a", "b", "c"])[0]).toBe(items[0]);
  });
});
