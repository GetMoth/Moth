import { describe, expect, it } from "vitest";
import type { InboxItem } from "./context";
import { bellLabel, countText, inboxFailed } from "./inboxText";

const failedRow = { id: "load-failed:x", info: true } as unknown as InboxItem;

describe("inbox text when a source could not load", () => {
  it("says it could not check instead of All clear", () => {
    expect(inboxFailed([failedRow])).toBe(true);
    expect(countText(0, true)).toBe("Couldn't load");
    expect(bellLabel(0, true)).toBe("Couldn't load notifications");
  });

  it("still counts real decisions first and says All clear when nothing failed", () => {
    expect(countText(2, true)).toBe("2 notifications");
    expect(countText(0)).toBe("No notifications");
    expect(bellLabel(0)).toBe("No notifications");
  });
});
