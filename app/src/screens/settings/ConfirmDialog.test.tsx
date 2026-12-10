import { render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { ConfirmDialog } from "./ConfirmDialog";

afterEach(() => {
  delete document.documentElement.dataset.tv;
});

describe("ConfirmDialog", () => {
  it("starts on Cancel on a TV, not on the action that removes something", () => {
    document.documentElement.dataset.tv = "1";
    render(<ConfirmDialog title="Remove key" confirm="Remove key" onClose={() => {}} onConfirm={() => {}} />);
    expect(screen.getByRole("button", { name: "Cancel" })).toHaveFocus();
  });
});
