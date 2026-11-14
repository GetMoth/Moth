import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { ProfilePicture } from "./ProfilePicture";

describe("ProfilePicture", () => {
  it("draws a decorative image when there is an address", () => {
    const { container } = render(<ProfilePicture url="art://localhost/avatar?v=1">M</ProfilePicture>);
    const img = container.querySelector("img");
    expect(img?.getAttribute("src")).toBe("art://localhost/avatar?v=1");
    expect(img?.getAttribute("alt")).toBe("");
    expect(screen.queryByText("M")).toBeNull();
  });

  it("draws the initial without an address", () => {
    const { container } = render(<ProfilePicture url={null}>M</ProfilePicture>);
    expect(container.querySelector("img")).toBeNull();
    expect(screen.getByText("M")).toBeInTheDocument();
  });

  it("falls back to the initial when the image cannot load", () => {
    const { container } = render(<ProfilePicture url="art://localhost/avatar?v=1">M</ProfilePicture>);
    fireEvent.error(container.querySelector("img") as HTMLImageElement);
    expect(container.querySelector("img")).toBeNull();
    expect(screen.getByText("M")).toBeInTheDocument();
  });
});
