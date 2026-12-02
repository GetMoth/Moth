import { describe, expect, it } from "vitest";
import { rimOf } from "./rim";

describe("rimOf", () => {
  it("follows the status, shows Up next for a queued unstarted game and nothing for a wishlist game", () => {
    expect(rimOf({ status: "finished", up_next_label: null })).toBe("finished");
    expect(rimOf({ status: "never", up_next_label: "#2" })).toBe("up-next");
    expect(rimOf({ status: "never", up_next_label: null })).toBe("never");
    expect(rimOf({ status: "wishlist", up_next_label: null })).toBeUndefined();
  });
});
