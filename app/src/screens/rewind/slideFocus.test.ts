import { afterEach, describe, expect, it } from "vitest";
import { enterSlide, inSlideControl, moveInSlide } from "./slideFocus";

const rect = (x: number, y: number) => () => ({ left: x, top: y, right: x + 80, bottom: y + 30, width: 80, height: 30, x, y, toJSON: () => ({}) }) as DOMRect;

function mount() {
  document.body.innerHTML = `<div class="rw" role="dialog" tabindex="-1"><button id="close">Close</button><div class="rw-stage"><button id="look">Look</button><button id="size">Size</button><button id="name">Name</button></div></div>`;
  const at = (id: string, x: number, y: number) => (document.getElementById(id)!.getBoundingClientRect = rect(x, y));
  at("close", 0, 0);
  at("look", 0, 100);
  at("size", 0, 160);
  at("name", 100, 160);
  const frame = document.querySelector<HTMLElement>(".rw")!;
  frame.focus();
  return frame;
}

afterEach(() => {
  document.body.innerHTML = "";
});

describe("slide focus", () => {
  it("down from the frame enters the slide's first control, not the top bar", () => {
    mount();
    expect(inSlideControl(document)).toBe(false);
    expect(enterSlide(document)).toBe(true);
    expect(document.activeElement?.id).toBe("look");
    expect(inSlideControl(document)).toBe(true);
  });

  it("a slide without controls is not entered", () => {
    document.body.innerHTML = `<div class="rw" role="dialog"><div class="rw-stage"><p>Nothing</p></div></div>`;
    expect(enterSlide(document)).toBe(false);
  });

  it("moves between controls and hands focus back to the frame when leaving upward", () => {
    const frame = mount();
    enterSlide(document);
    moveInSlide(document, [0, 1]);
    expect(document.activeElement?.id).toBe("size");
    moveInSlide(document, [1, 0]);
    expect(document.activeElement?.id).toBe("name");
    moveInSlide(document, [0, 1]);
    expect(document.activeElement?.id).toBe("name");
    moveInSlide(document, [-1, 0]);
    moveInSlide(document, [0, -1]);
    expect(document.activeElement?.id).toBe("look");
    moveInSlide(document, [0, -1]);
    expect(document.activeElement).toBe(frame);
  });
});
