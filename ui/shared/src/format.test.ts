import { describe, expect, it } from 'vitest'
import { formatCodec, formatDuration, formatSize } from './format'

describe('formatSize', () => {
  it('formats bytes', () => {
    expect(formatSize(0)).toBe('0 B')
    expect(formatSize(1023)).toBe('1023 B')
  })

  it('formats larger units', () => {
    expect(formatSize(1024)).toBe('1 KB')
    expect(formatSize(1536)).toBe('1.5 KB')
    expect(formatSize(2.5 * 1024 * 1024)).toBe('2.5 MB')
    expect(formatSize(3 * 1024 * 1024 * 1024)).toBe('3 GB')
  })

  it('refuses invalid input', () => {
    expect(formatSize(-1)).toBe('—')
    expect(formatSize(Number.NaN)).toBe('—')
  })
})

describe('formatDuration', () => {
  it('formats minutes and seconds', () => {
    expect(formatDuration(0)).toBe('0:00')
    expect(formatDuration(65)).toBe('1:05')
    expect(formatDuration(600)).toBe('10:00')
  })

  it('formats hours', () => {
    expect(formatDuration(3600)).toBe('1:00:00')
    expect(formatDuration(7325)).toBe('2:02:05')
  })

  it('refuses invalid input', () => {
    expect(formatDuration(-1)).toBe('—')
    expect(formatDuration(Number.NaN)).toBe('—')
  })
})

it('writes codecs the way people do', () => {
  expect(['h264', 'hevc', 'av1', 'pcm_s16le', 'ALAC', 'Opus'].map(formatCodec)).toEqual([
    'H.264',
    'HEVC',
    'AV1',
    'PCM',
    'ALAC',
    'Opus',
  ])
})
