import { describe, expect, it } from "vitest";
import { fromIpc, messageOf, MothError } from "./errors";

describe("errors", () => {
  it("turns an IpcError rejection into a MothError that carries the code and the sentence", () => {
    const e = fromIpc({ code: "busy", message: "Moth is busy right now." });
    expect(e).toBeInstanceOf(MothError);
    expect(e).toBeInstanceOf(Error);
    expect(messageOf(e)).toBe("Moth is busy right now.");
    expect((e as MothError).code).toBe("busy");
  });

  it("leaves other rejections alone", () => {
    const plain = new Error("plugin failed");
    expect(fromIpc(plain)).toBe(plain);
    expect(fromIpc("text")).toBe("text");
    expect(messageOf("text")).toBe("text");
  });

  it("reads the message and code of a raw IpcError too", () => {
    expect(messageOf({ code: "invalid", message: "Pick a name." })).toBe("Pick a name.");
  });
});
