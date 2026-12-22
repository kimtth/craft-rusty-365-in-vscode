/** VS Code cannot hear keys that are pressed inside a framed page, so its main ones are passed on. */
const KEYS = new Set(['F1', 'Control+p', 'Control+Shift+P', 'Control+w', 'Control+`'])

/** `send` posts to the page around this one. Outside VS Code nothing is passed on. */
export function passKeys(target, send) {
  if (new URLSearchParams(location.search).get('host') !== 'vscode') return
  target.addEventListener(
    'keydown',
    (event) => {
      const { key, code, keyCode, ctrlKey, shiftKey, altKey, metaKey } = event
      if (!KEYS.has(`${ctrlKey ? 'Control+' : ''}${shiftKey ? 'Shift+' : ''}${key}`) || altKey || metaKey) return
      event.preventDefault()
      event.stopImmediatePropagation()
      send({ type: 'key', event: { key, code, keyCode, ctrlKey, shiftKey } })
    },
    true,
  )
}
