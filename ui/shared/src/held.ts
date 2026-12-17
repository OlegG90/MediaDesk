import { attempt, find } from './dom'

/** A library only one app at a time can use. */
interface Library {
  label: string
  /** Opens it here; gives the app that has it, if another one does. */
  open(): Promise<string | null>
  /** Closes the app that has it, and opens it here. */
  takeOver(): Promise<unknown>
}

const TEMPLATE = `
  <h1></h1>
  <p class="why"></p>
  <p class="error" hidden></p>
  <p><button type="button" class="primary"></button></p>
`

/**
 * Opens a library; while another app has it, `view` says which one and offers
 * to close it. `onAnswer` hears each time whether it opened. Ends once it has.
 */
export function openLibrary(
  view: HTMLElement,
  { label, open, takeOver }: Library,
  onAnswer: (opened: boolean) => void,
): Promise<void> {
  view.innerHTML = TEMPLATE
  find(view, 'h1').textContent = label
  const why = find(view, '.why')
  const error = find(view, '.error')
  const button = find<HTMLButtonElement>(view, 'button')
  return new Promise((resolve) => {
    let opened = false
    const answer = (now: boolean): void => {
      if (opened) return
      opened = now
      onAnswer(now)
      if (!now) return
      window.removeEventListener('focus', tryOpen)
      resolve()
    }
    const tryOpen = (): void => {
      open().then(
        (holder) => {
          answer(holder === null)
          if (holder === null) return
          why.textContent = `${holder} is open and has the ${label} library. Only one app at a time can use it.`
          button.textContent = `Close ${holder} and open ${label} here`
        },
        (reason) => {
          why.textContent = `The ${label} library can't be opened: ${reason}`
          button.textContent = 'Try again'
          answer(false)
        },
      )
    }
    button.addEventListener('click', () => {
      button.disabled = true
      void attempt(error, async () => {
        await takeOver()
        answer(true)
      }).finally(() => (button.disabled = false))
    })
    // The other app may be closed by now.
    window.addEventListener('focus', tryOpen)
    tryOpen()
  })
}
