/** How narrow and wide a panel may be, and its width until the user changes it. */
export interface Range {
  min: number
  max: number
  usual: number
}

export const LEFT: Range = { min: 160, max: 400, usual: 240 }
export const RIGHT: Range = { min: 280, max: 640, usual: 360 }
/** Room the content keeps between the panels. */
const CONTENT = 420
/** What stays in sight of it under a right panel that covers it, where possible. */
const STRIP = 60

interface Widths {
  left: number
  /** The most the left panel can be given now. */
  leftMost: number
  right: number
  rightMost: number
  /** There is no room beside the content: the right panel covers a part of it. */
  over: boolean
}

const between = (min: number, value: number, max: number): number => Math.round(Math.max(min, Math.min(value, max)))

/** The widths the panels get in a window this wide. A closed one has none; one that is `null` in `wanted` is closed. */
export function widths(all: number, wanted: { left: number | null; right: number | null }): Widths {
  const { left, right } = wanted
  const room = all - CONTENT
  const over = right !== null && room < RIGHT.min + (left === null ? 0 : LEFT.min)
  // The right one gives way first, down to its narrowest.
  const leftMost = between(LEFT.min, room - (right === null || over ? 0 : RIGHT.min), LEFT.max)
  const leftNow = left === null ? 0 : between(LEFT.min, left, leftMost)
  const rightMost = between(Math.min(RIGHT.min, all), over ? all - leftNow - STRIP : room - leftNow, RIGHT.max)
  const rightNow = right === null ? 0 : between(Math.min(RIGHT.min, all), right, rightMost)
  return { left: leftNow, leftMost, right: rightNow, rightMost, over }
}
