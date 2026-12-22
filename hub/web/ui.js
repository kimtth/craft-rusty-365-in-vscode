/** Small helpers for building pages: elements, icons and menus. */

/** `h('button.primary', { title }, ...children)`; functions become event handlers. */
export function h(tag, attributes = {}, ...children) {
  const [name, ...classes] = tag.split('.')
  const element = document.createElement(name)
  element.classList.add(...classes.filter(Boolean))
  for (const [key, value] of Object.entries(attributes)) {
    if (typeof value === 'function') element.addEventListener(key, value)
    else if (key.startsWith('aria-') || key === 'style') element.setAttribute(key, value)
    else element[key] = value
  }
  element.append(...children.filter((child) => child !== null && child !== undefined && child !== false && child !== ''))
  return element
}

export const icon = (name) => h('span.i', { style: `--i: url(${new URL(`icons/${name}.svg`, document.baseURI)})`, 'aria-hidden': 'true' })

export const iconButton = (name, label, click, attributes = {}) =>
  h('button.icon-button', { type: 'button', title: label, 'aria-label': label, click, ...attributes }, icon(name))

/** Fills `<span data-icon="name">` written in the page's HTML. */
export function drawIcons(root = document) {
  for (const place of root.querySelectorAll('[data-icon]')) place.replaceWith(icon(place.dataset.icon))
}

/** A menu below `anchor`. Items are `[icon, label, action]`, or null for a line. */
export function menu(anchor, items) {
  document.querySelector('.menu')?.remove()
  const close = () => {
    list.remove()
    window.removeEventListener('pointerdown', outside, true)
    window.removeEventListener('blur', close)
  }
  const outside = (event) => list.contains(event.target) || close()
  const list = h(
    'div.menu',
    { role: 'menu', keydown: (event) => event.key === 'Escape' && (close(), anchor.focus()) },
    ...items.map((item) =>
      item === null
        ? h('hr')
        : h('button', { type: 'button', role: 'menuitem', click: () => (close(), item[2]()) }, typeof item[0] === 'string' ? icon(item[0]) : item[0], item[1]),
    ),
  )
  document.body.append(list)
  const at = anchor.getBoundingClientRect()
  list.style.left = `${Math.max(8, Math.min(at.left, innerWidth - list.offsetWidth - 8))}px`
  list.style.top = `${at.bottom + 4 + list.offsetHeight > innerHeight ? Math.max(8, at.top - list.offsetHeight - 4) : at.bottom + 4}px`
  window.addEventListener('pointerdown', outside, true)
  window.addEventListener('blur', close)
  list.querySelector('button')?.focus()
}
