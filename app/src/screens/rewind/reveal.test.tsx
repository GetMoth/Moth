import { render } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { Reveal } from "./reveal";
import { PODIUM_DELAYS, REVEAL_STEP, revealAttrs, staggerAt } from "./revealUtil";

afterEach(() => {
  delete document.documentElement.dataset.motion;
});

describe("reveal", () => {
  it("plays the named entrance after its delay", () => {
    const { container } = render(
      <Reveal kind="pop" delay={0.6}>
        x
      </Reveal>,
    );
    const el = container.firstElementChild as HTMLElement;
    expect(el).toHaveClass("rv", "rv-pop");
    expect(el.style.getPropertyValue("--d")).toBe("0.60s");
  });

  it("renders the tag asked for and merges class and style", () => {
    const { container } = render(
      <Reveal as="li" className="mine" style={{ color: "red" }}>
        x
      </Reveal>,
    );
    const el = container.firstElementChild as HTMLElement;
    expect(el.tagName).toBe("LI");
    expect(el).toHaveClass("rv-rise", "mine");
    expect(el.style.color).toBe("red");
  });

  it("sits in its final state under reduced motion", () => {
    document.documentElement.dataset.motion = "reduce";
    const { container } = render(<Reveal kind="tilt">x</Reveal>);
    const el = container.firstElementChild as HTMLElement;
    expect(el).toHaveAttribute("data-still", "true");
    expect(el.className).toBe("rv");
  });

  it("staggers siblings by .12 s and the podium 0, .3, .6", () => {
    expect([0, 1, 2].map((i) => staggerAt(0.5, i))).toEqual([0.5, 0.5 + REVEAL_STEP, 0.5 + 2 * REVEAL_STEP]);
    expect(PODIUM_DELAYS).toEqual([0, 0.3, 0.6]);
    expect(revealAttrs("rise", 0.24, false).style).toMatchObject({ "--d": "0.24s" });
  });
});
