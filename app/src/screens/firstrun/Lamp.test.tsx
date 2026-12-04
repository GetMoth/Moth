import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import type { FirstRunLamp } from "../../bindings/FirstRunLamp";
import { Lamp } from "./Lamp";

const lamp = (over: Partial<FirstRunLamp>): FirstRunLamp => ({
  state: "covers",
  share: 0.5,
  head: ["", "30", " / ", "60", " covers stored"],
  line: "60 games read from Steam",
  line_done: true,
  retry_label: null,
  retry_scope: null,
  name: "Import progress",
  ...over,
});

describe("the import lamp", () => {
  it("is a progressbar while the import runs", () => {
    render(<Lamp lamp={lamp({})} busy={false} onRetry={() => {}} />);
    expect(screen.getByRole("progressbar", { name: "Import progress" })).toHaveAttribute("aria-valuetext", "30 / 60 covers stored");
  });

  it("is a picture with its name once the import is done, not a progressbar", () => {
    render(<Lamp lamp={lamp({ state: "done", share: 1, head: ["", "60", " / ", "60", " covers stored"] })} busy={false} onRetry={() => {}} />);
    expect(screen.queryByRole("progressbar")).toBeNull();
    expect(screen.getByRole("img", { name: "Import progress" })).toBeInTheDocument();
  });
});
