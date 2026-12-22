import { expect, it } from 'vitest'
import { splitLinks } from './links'

const links = (text: string): string[] => splitLinks(text).filter(({ isLink }) => isLink).map((part) => part.text)

it('finds the addresses in a text', () => {
  expect(splitLinks('Опис: https://a.org/x?y=1.\nДалі')).toEqual([
    { text: 'Опис: ', isLink: false },
    { text: 'https://a.org/x?y=1', isLink: true },
    { text: '.\nДалі', isLink: false },
  ])
  expect(links('(https://en.wikipedia.org/wiki/Dusk_(film)), http://b.org')).toEqual(['https://en.wikipedia.org/wiki/Dusk_(film)', 'http://b.org'])
  expect(links('[Dusk](https://a.org/dusk)')).toEqual(['https://a.org/dusk'])
})

it('leaves other text as it is', () => {
  expect(splitLinks('file://x javascript:alert(1) a.org')).toEqual([{ text: 'file://x javascript:alert(1) a.org', isLink: false }])
  expect(splitLinks('')).toEqual([])
})
