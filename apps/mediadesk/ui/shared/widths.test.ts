import { describe, expect, it } from 'vitest'
import { widths } from './widths'

const now = (all: number, left: number | null, right: number | null): [number, number, boolean] => {
  const { left: l, right: r, over } = widths(all, { left, right })
  return [l, r, over]
}

describe('widths', () => {
  it('gives the panels what was chosen while there is room', () => {
    expect(now(1200, 240, 360)).toEqual([240, 360, false])
  })

  it('gives a closed panel nothing, and its room to the others', () => {
    expect(now(1200, null, 360)).toEqual([0, 360, false])
    expect(now(1200, 240, null)).toEqual([240, 0, false])
    expect(widths(1000, { left: 240, right: 360 }).rightMost).toBe(340)
    expect(widths(1000, { left: null, right: 360 }).rightMost).toBe(580)
  })

  it('narrows the right panel first, then the left one', () => {
    expect(now(980, 240, 360)).toEqual([240, 320, false])
    expect(now(900, 240, 360)).toEqual([200, 280, false])
  })

  it('puts the right panel over the content when there is no room beside it', () => {
    expect(now(860, 240, 360)).toEqual([160, 280, false])
    expect(now(859, 240, 360)).toEqual([240, 360, true])
    expect(now(800, null, 360)).toEqual([0, 360, false])
  })

  it('covers neither the left panel nor all of the content while there is room', () => {
    expect(now(700, 240, 640)).toEqual([240, 400, true])
  })

  it('keeps the right panel inside the narrowest window', () => {
    expect(now(260, null, 360)).toEqual([0, 260, true])
  })
})
