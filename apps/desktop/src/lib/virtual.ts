/** Fixed-row-height virtualisation helpers for the message list. */

export interface WindowRange {
  /** First row index rendered (inclusive). */
  start: number;
  /** Last row index rendered (exclusive). */
  end: number;
  /** Height of the spacer above the rendered rows, in px. */
  topPad: number;
  /** Height of the spacer below the rendered rows, in px. */
  bottomPad: number;
}

/**
 * Compute which rows of a fixed-height list are visible in the viewport.
 *
 * `scrollTop` is clamped to `[0, max(0, total * rowHeight - viewportHeight)]`
 * so rubber-band overscroll never produces negative or out-of-range indices.
 */
export function computeWindow(
  scrollTop: number,
  viewportHeight: number,
  rowHeight: number,
  total: number,
  overscan = 6,
): WindowRange {
  if (total <= 0 || rowHeight <= 0 || !Number.isFinite(rowHeight)) {
    return { start: 0, end: 0, topPad: 0, bottomPad: 0 };
  }
  const maxScroll = Math.max(0, total * rowHeight - Math.max(0, viewportHeight));
  const clamped = Math.min(Math.max(0, Number.isFinite(scrollTop) ? scrollTop : 0), maxScroll);
  const visible = Math.ceil(Math.max(0, viewportHeight) / rowHeight) + 1;
  const first = Math.floor(clamped / rowHeight);
  const start = Math.max(0, first - Math.max(0, overscan));
  const end = Math.min(total, first + visible + Math.max(0, overscan));
  return {
    start,
    end,
    topPad: start * rowHeight,
    bottomPad: Math.max(0, (total - end) * rowHeight),
  };
}
