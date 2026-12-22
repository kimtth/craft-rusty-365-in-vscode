/**
 * The interface language and theme. Korean is the source text; `translator` looks up the other
 * languages and shows Korean for a missing entry.
 *
 * The page address (`?lang=ja&theme=dark`) comes first, then the choice stored by the app, then
 * the language of the system.
 */
export const LANGUAGES = [['ko', '한국어'], ['en', 'English'], ['ja', '日本語']]

const query = new URLSearchParams(location.search)
const known = (code) => LANGUAGES.find(([name]) => name === code?.slice(0, 2).toLowerCase())?.[0]

export const language = known(query.get('lang')) ?? known(localStorage.getItem('language')) ?? navigator.languages.map(known).find(Boolean) ?? 'en'
export const locale = { ko: 'ko-KR', en: 'en-US', ja: 'ja-JP' }[language]
document.documentElement.lang = language

export function applyTheme() {
  const theme = query.get('theme') ?? localStorage.getItem('theme')
  if (theme === 'light' || theme === 'dark') document.documentElement.dataset.theme = theme
  else delete document.documentElement.dataset.theme
}
applyTheme()
window.addEventListener('storage', (event) => event.key === 'theme' && applyTheme())

/** `t('{name} 저장', { name })`, with `tables` as `{ en: { korean: english }, ja: { ... } }`. */
export function translator(tables) {
  const table = tables[language] ?? {}
  return (text, values = {}) => (table[text] ?? text).replace(/\{(\w+)\}/g, (whole, key) => values[key] ?? whole)
}

/** Translates the Korean text and labels written in the page's HTML. */
export function translatePage(t, root = document.body) {
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT)
  while (walker.nextNode()) {
    const text = walker.currentNode.data.trim()
    if (text) walker.currentNode.data = walker.currentNode.data.replace(text, t(text))
  }
  for (const name of ['title', 'placeholder', 'aria-label']) {
    for (const element of root.querySelectorAll(`[${name}]`)) element.setAttribute(name, t(element.getAttribute(name)))
  }
}
