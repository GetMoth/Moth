import { render } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import type { Chapter } from "../../bindings/Chapter";
import fixture from "../../api/fixtures/year/default.json";
import { ChapterStory } from "./ChapterPanel";

const chapter = (fixture as unknown as { overview: { chapter: Chapter } }).overview.chapter;

describe("ChapterStory", () => {
  it("shows the four stats by default and leaves them out when they repeat the card", () => {
    const shown = render(<ChapterStory chapter={chapter} rewind={null} onOpen={() => {}} />);
    expect(shown.container.querySelector(".yr-chapter-stats")).not.toBeNull();
    shown.unmount();
    const hidden = render(<ChapterStory chapter={chapter} rewind={null} hideStats onOpen={() => {}} />);
    expect(hidden.container.querySelector(".yr-chapter-stats")).toBeNull();
    expect(hidden.container.querySelector(".yr-covers-row")).not.toBeNull();
  });
});
