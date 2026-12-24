import { describe, expect, it } from "vitest";
import { computeWindow } from "./virtual";

describe("computeWindow", () => {
  it("returns an empty window for empty lists or invalid row heights", () => {
    expect(computeWindow(0, 600, 88, 0)).toEqual({ start: 0, end: 0, topPad: 0, bottomPad: 0 });
    expect(computeWindow(0, 600, 0, 10)).toEqual({ start: 0, end: 0, topPad: 0, bottomPad: 0 });
  });

  it("renders roughly a viewport of rows plus overscan", () => {
    const range = computeWindow(0, 600, 88, 100, 4);
    // ceil(600 / 88) + 1 = 8 visible rows, plus 4 overscan below, clamped by start=0.
    expect(range.start).toBe(0);
    expect(range.end).toBe(12);
    expect(range.topPad).toBe(0);
    expect(range.bottomPad).toBe((100 - 12) * 88);
  });

  it("scales the spacer paddings with the scroll position", () => {
    // first = 50, visible = ceil(600 / 88) + 1 = 8, start = 50 - 4 = 46,
    // end = 50 + 8 + 4 = 62.
    const range = computeWindow(88 * 50, 600, 88, 100, 4);
    expect(range.start).toBe(46);
    expect(range.end).toBe(62);
    expect(range.topPad).toBe(46 * 88);
    expect(range.bottomPad).toBe((100 - 62) * 88);
  });

  it("clamps rubber-band overscroll at both ends", () => {
    const atEnd = computeWindow(10_000_000, 600, 88, 20, 2);
    expect(atEnd.end).toBe(20);
    expect(atEnd.bottomPad).toBe(0);

    const negative = computeWindow(-500, 600, 88, 20, 2);
    expect(negative.start).toBe(0);
    expect(negative.topPad).toBe(0);
  });

  it("never renders more rows than exist when the list is shorter than the viewport", () => {
    const range = computeWindow(0, 900, 88, 5, 6);
    expect(range.start).toBe(0);
    expect(range.end).toBe(5);
    expect(range.bottomPad).toBe(0);
  });
});
