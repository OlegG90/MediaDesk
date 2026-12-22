/** Splits a text into plain parts and the web addresses in it. */
export function splitLinks(text: string): { text: string; isLink: boolean }[] {
  const parts: { text: string; isLink: boolean }[] = []
  let end = 0
  for (const { 0: match, index } of text.matchAll(/https?:\/\/[^\s<>"«»“”]+/g)) {
    const address = trimmed(match)
    if (index > end) parts.push({ text: text.slice(end, index), isLink: false })
    parts.push({ text: address, isLink: true })
    end = index + address.length
  }
  if (end < text.length) parts.push({ text: text.slice(end), isLink: false })
  return parts
}

/** The address without what belongs to the sentence around it: "(see https://a.org/b_(film))." */
function trimmed(address: string): string {
  const count = (sign: string): number => address.split(sign).length - 1
  for (;;) {
    const last = address.at(-1) ?? ''
    const isOpen = (last === ')' && count(')') > count('(')) || (last === ']' && count(']') > count('['))
    if (!isOpen && !'.,;:!?…\'*`'.includes(last)) return address
    address = address.slice(0, -1)
  }
}
