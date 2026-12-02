import { render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { setCoverUrls } from "../../components/coverImage";
import { CoverButton } from "./CoverButton";

describe("Tonight's cover buttons", () => {
  afterEach(() => setCoverUrls({}));

  it("hold a cover layer: the picture as a lazy <img> while it loads, with no placeholder and no background image", () => {
    setCoverUrls({ "30": "art://localhost/30_cover.jpg?v=1" });
    render(<CoverButton name="Celeste" appid="30" />);
    const button = screen.getByRole("button", { name: "Open Celeste" });
    expect(button.style.backgroundImage).toBe("");
    expect(button.querySelector("img.m-cover-img")).toHaveAttribute("src", "art://localhost/30_cover.jpg?v=1");
    expect(button.querySelector(".m-cover-ph")).toBeNull();
  });

  it("draw the CSS placeholder with the name when the game has no cover", () => {
    render(<CoverButton name="Celeste" appid="31" />);
    const button = screen.getByRole("button", { name: "Open Celeste" });
    expect(button.querySelector(".m-cover-art")!.getAttribute("style")).toContain("gradient(");
    expect(button.querySelector(".m-cover-ph")).toHaveTextContent("Celeste");
  });
});
