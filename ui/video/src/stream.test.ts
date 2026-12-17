import { expect, it } from 'vitest'
import { streamRow } from './stream'

it('describes a track by its kind', () => {
  expect(streamRow({ codecType: 'video', codecName: 'h264', width: 1920, height: 1080, sampleRate: 1 })).toEqual([
    'Video',
    'H.264, 1920×1080',
  ])
  expect(streamRow({ codecType: 'audio', codecName: 'aac', channels: 6, sampleRate: 44100, language: 'eng' })).toEqual([
    'Audio',
    'AAC, 6 ch, 44.1 kHz, eng',
  ])
  expect(streamRow({ codecType: 'subtitle' })).toEqual(['Subtitles', 'Unknown'])
})
