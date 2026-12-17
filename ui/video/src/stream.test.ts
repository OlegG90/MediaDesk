import { expect, it } from 'vitest'
import { streamText } from './stream'

it('describes a track by its kind', () => {
  expect(streamText({ codecType: 'video', codecName: 'h264', width: 1920, height: 1080, sampleRate: 1 })).toBe(
    'video · h264 · 1920×1080',
  )
  expect(streamText({ codecType: 'audio', codecName: 'aac', channels: 6, sampleRate: 48000, language: 'eng' })).toBe(
    'audio · aac · 6 ch · 48 kHz · eng',
  )
  expect(streamText({ codecType: 'subtitle' })).toBe('subtitle')
})
