import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { Lengths, MainTime } from "./OverviewTab";

describe("Lengths", () => {
  it("shows each length that exists with its hours and where they came from", () => {
    render(
      <Lengths
        lengths={{
          parts: [
            { key: "main", label: "Main story", hours_label: "12h" },
            { key: "extras", label: "main + extras", hours_label: "18h" },
            { key: "full", label: "100%", hours_label: "30h" },
          ],
          source: "Times from IGDB.",
          choice: { label: "Length that counts", selected: "main", used: "main", options: [], enabled: false, note: "Only HowLongToBeat lengths can be chosen." },
        }}
        onChoose={() => {}}
      />,
    );
    const box = screen.getByTestId("lengths");
    expect([...box.querySelectorAll(".cd-legend-item")].map((e) => e.textContent)).toEqual(["Main story 12h", "main + extras 18h", "100% 30h"]);
    expect(box.textContent).toContain("Times from IGDB.");
    expect(box.textContent).toContain("Only HowLongToBeat lengths can be chosen.");
    expect(screen.queryByRole("radiogroup")).toBeNull();
  });

  it("offers the three lengths when HowLongToBeat is the source and reports the pick", async () => {
    const onChoose = vi.fn();
    render(
      <Lengths
        lengths={{
          parts: [],
          source: "Times from HowLongToBeat.",
          choice: {
            label: "Length that counts",
            selected: "main",
            used: "main",
            options: [
              { key: "main", label: "Main story", hours_label: "12h" },
              { key: "extras", label: "Main + extras", hours_label: "18h" },
              { key: "complete", label: "Completionist", hours_label: null },
            ],
            enabled: true,
            note: null,
          },
        }}
        onChoose={onChoose}
      />,
    );
    const group = screen.getByRole("radiogroup", { name: "Length that counts" });
    expect((screen.getByRole("radio", { name: "Main story" }) as HTMLInputElement).checked).toBe(true);
    expect(group.querySelectorAll("input").length).toBe(3);
    await userEvent.click(screen.getByRole("radio", { name: "Main + extras" }));
    expect(onChoose).toHaveBeenCalledWith("extras");
  });
});

describe("MainTime", () => {
  it("shows why there is no length next to the box", () => {
    render(<MainTime entry={{ label: "Main story", hours: null, hint: "No length yet: HowLongToBeat refused the request." }} onSave={vi.fn()} />);
    expect(screen.getByText(/HowLongToBeat refused the request/)).toBeInTheDocument();
  });

  it("saves the typed main-story hours in either decimal style", async () => {
    const onSave = vi.fn();
    render(<MainTime entry={{ label: "Main story", hours: null, hint: null }} onSave={onSave} />);
    const save = screen.getByRole("button", { name: "Save" });
    expect((save as HTMLButtonElement).disabled).toBe(true);
    await userEvent.type(screen.getByLabelText("Main story"), "12,5");
    await userEvent.click(save);
    expect(onSave).toHaveBeenCalledWith(12.5);
  });

  it("refuses what is not a number of hours and keeps an unchanged time unsaved", async () => {
    const onSave = vi.fn();
    render(<MainTime entry={{ label: "Main story", hours: 20, hint: null }} onSave={onSave} />);
    const field = screen.getByLabelText("Main story");
    expect((field as HTMLInputElement).value).toBe("20");
    expect((screen.getByRole("button", { name: "Save" }) as HTMLButtonElement).disabled).toBe(true);
    await userEvent.clear(field);
    await userEvent.type(field, "soon");
    expect(screen.getByRole("alert").textContent).toContain("isn't a number of hours");
    await userEvent.clear(field);
    await userEvent.type(field, "0");
    await userEvent.keyboard("{Enter}");
    expect(onSave).not.toHaveBeenCalled();
  });
});
