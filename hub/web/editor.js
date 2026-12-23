/**
 * One document in one editor. The page that frames this one gives it a file and stores what it saves:
 *   in:  { type: 'open', name, bytes }, { type: 'save' }
 *   out: { type: 'loaded' }, { type: 'protected' }, { type: 'openOutside' }, { type: 'reveal' }, { type: 'save', name, bytes, copy }, { type: 'dirty', dirty }, { type: 'failed', error }
 * `copy` is true for exports and Save As: the opened file stays as it is.
 */
import { kindOf } from './formats.js'
import { language, locale, translator } from './i18n.js'
import tables from './tools.strings.js'
import { passKeys } from './keys.js'
import { h, icon } from './ui.js'

const t = translator(tables)
const stage = document.getElementById('stage')
const status = document.getElementById('status')
status.textContent = t('편집기를 여는 중…')
let parentOrigin = null
let current = null

const send = (message, transfer = []) => {
  if (parentOrigin) window.parent.postMessage(message, parentOrigin, transfer)
}
const fail = (error) => {
  status.textContent = String(error)
  status.classList.add('error')
  status.hidden = false
  status.style.display = ''
  send({ type: 'failed', error: String(error) })
}
const save = (name, bytes, copy) => send({ type: 'save', name, bytes, copy }, [bytes])
const dirty = (value) => send({ type: 'dirty', dirty: value })

/** The Craft apps take their language from the browser, and Excel's app also from its last visit. */
function tellLanguage() {
  Object.defineProperty(navigator, 'language', { get: () => locale })
  Object.defineProperty(navigator, 'languages', { get: () => [locale] })
  const key = 'gridcraft.ui'
  const kept = localStorage.getItem(key)
  if (kept) localStorage.setItem(key, JSON.stringify({ ...JSON.parse(kept), language }))
}

const CANVAS = { wordcraft: 'wordcraft_canvas', gridcraft: 'gridcraft_canvas', deckcraft: 'deckcraft_canvas', pdfcraft: 'pdfcraft', hubedit: 'hubedit_canvas' }

/** The Craft apps and our own editors draw on a canvas and talk through events on it. */
async function canvasEditor(kind, file) {
  const { app } = kind
  const own = app === 'hubedit'
  tellLanguage()
  const { editorFonts, fontsFor } = await import('./fonts.js')
  const canvas = h('canvas', { id: CANVAS[app], tabIndex: 0 })
  Object.assign(canvas.dataset, {
    host: 'page',
    lang: language,
  })
  if (own) Object.assign(canvas.dataset, await editorFonts())
  else window.pageFonts = await fontsFor(file.bytes, kind.id === 'pdf')
  const box = h('div', {}, canvas)
  box.id = 'canvas-box'
  stage.append(box)

  const on = (type, handler) => canvas.addEventListener(`${app}:${type}`, (event) => handler(event.detail ?? {}))
  const tell = (type, detail = {}) => canvas.dispatchEvent(new CustomEvent(`${app}:${type}`, { detail }))
  const command = (id, value = null, bytes) => tell('command', { id, value: JSON.stringify(value), bytes })
  const ready = new Promise((resolve, reject) => {
    on('ready', resolve)
    on('failed', ({ error }) => reject(new Error(error)))
  })
  let name = file.name
  on('save', (detail) => save(detail.name, detail.bytes, Boolean(detail.export) || Boolean(detail.saveAs) || detail.name !== name))
  on('dirty', (detail) => dirty(Boolean(detail.dirty)))
  on('failed', ({ error }) => send({ type: 'failed', error }))
  let update = () => {}
  if (own) {
    on('preview', ({ html }) => showPreview(html))
    on('state', ({ state }) => update(JSON.parse(state)))
  }

  const module = await import(`./apps/${app}/${app}.js`)
  await module.default({ module_or_path: new URL(`./apps/${app}/${app}_bg.wasm`, import.meta.url) })
  await ready
  if (own) {
    const { addTools } = await import('./tools.js')
    const [bar, facts] = [document.getElementById('bar'), document.getElementById('facts')]
    update = addTools({ kind, bar, stage, box, facts, send: command, focus: () => canvas.focus() })
    const dark = matchMedia('(prefers-color-scheme: dark)')
    const theme = () => command('theme', document.documentElement.dataset.theme ?? (dark.matches ? 'dark' : 'light'))
    dark.addEventListener('change', theme)
    window.addEventListener('storage', theme)
    window.addEventListener('keydown', (event) => {
      if (!event.ctrlKey || event.key.toLowerCase() !== 'k') return
      event.preventDefault()
      send({ type: 'palette' })
    })
    theme()
  }
  const open = (next) => {
    name = next.name
    tell('open', { name, bytes: next.bytes })
  }
  open(file)
  canvas.focus()
  return { open, save: own ? () => tell('save-now') : () => pressSave(canvas) }
}

/** The Craft apps save through the page only from their own Save command, which Ctrl+S runs. */
function pressSave(canvas) {
  canvas.focus()
  for (const type of ['keydown', 'keyup']) {
    document.activeElement.dispatchEvent(new KeyboardEvent(type, { key: 's', code: 'KeyS', ctrlKey: true, bubbles: true, cancelable: true }))
  }
}

/** The page as a browser shows it. The sandbox runs no scripts and keeps it away from the app. */
function showPreview(html) {
  let frame = document.getElementById('preview')
  if (!frame) {
    frame = h('iframe', { title: t('미리보기') })
    frame.id = 'preview'
    frame.setAttribute('sandbox', '')
    stage.append(frame)
  }
  frame.srcdoc = html ?? ''
}

/** draw.io in its embed mode: JSON messages between the frame and this page. */
async function drawio(file) {
  const empty = `<mxfile><diagram name="${t('쪽 1')}"><mxGraphModel><root><mxCell id="0"/><mxCell id="1" parent="0"/></root></mxGraphModel></diagram></mxfile>`
  const options = new URLSearchParams({ embed: 1, proto: 'json', offline: 1, stealth: 1, libraries: 1, noExitBtn: 1, saveAndExit: 0, spin: 1, lang: language })
  const frame = h('iframe', { src: `drawio/index.html?${options}`, title: 'draw.io' })
  let { name } = file
  let xml = ''
  const tell = (message) => frame.contentWindow.postMessage(JSON.stringify(message), location.origin)
  const write = () => {
    save(name, new TextEncoder().encode(xml).buffer, false)
    dirty(false)
    tell({ action: 'status', message: '', modified: false })
  }
  const ready = new Promise((resolve) => {
    window.addEventListener('message', (event) => {
      if (event.source !== frame.contentWindow || event.origin !== location.origin || typeof event.data !== 'string') return
      const message = JSON.parse(event.data)
      if (message.event === 'init') resolve()
      if (message.event === 'autosave') {
        xml = message.xml
        dirty(true)
      }
      if (message.event === 'save') {
        xml = message.xml
        write()
      }
    })
  })
  stage.append(frame)
  await ready
  const open = (next) => {
    name = next.name
    xml = new TextDecoder().decode(next.bytes) || empty
    tell({ action: 'load', autosave: 1, xml, title: name })
    dirty(next.bytes.byteLength === 0)
  }
  open(file)
  return { open, save: write }
}

async function rhwp(file) {
  const { openStudio } = await import('./rhwp.js')
  return openStudio({ t, stage, file, save, dirty, fail: (error) => send({ type: 'failed', error }) })
}

/**
 * Whether only Office or a PDF reader can open the file: 'label' when a sensitivity label encrypts it for
 * certain people, 'password' when it has a password. Labels without encryption are plain files.
 */
function protection(bytes) {
  const text = new TextDecoder('latin1').decode(bytes)
  const wide = (word) => [...word].join('\0')
  if (text.startsWith('%PDF')) return text.includes('MicrosoftIRMServices') ? 'label' : null
  if (!text.startsWith('\xD0\xCF\x11\xE0')) return null
  if (text.includes(wide('DRMEncrypted')) || text.includes(wide('DRMContent'))) return 'label'
  return text.includes(wide('EncryptedPackage')) ? 'password' : null
}

/** Says why the file cannot be edited here, and hands it to the program that can. */
function showProtected(file, reason) {
  const [title, text] =
    reason === 'label'
      ? [t('보호된 파일입니다'), t('{name}은(는) 민감도 레이블로 암호화되어 있습니다. 권한은 Microsoft 365 앱에서만 확인할 수 있습니다.', { name: file.name })]
      : [t('암호가 걸린 파일입니다'), t('{name}은(는) 여기서 열 수 없습니다. 원래 앱에서 암호를 입력하세요.', { name: file.name })]
  const page = h(
    'div.protected',
    {},
    icon('lock'),
    h('h1', { textContent: title }),
    h('p', { textContent: text }),
    h('button.button', { type: 'button', textContent: t('폴더에서 보기'), click: () => send({ type: 'reveal' }) }),
    h('button.button.primary', { type: 'button', textContent: t('원래 앱에서 열기'), click: () => send({ type: 'openOutside' }) }),
  )
  stage.replaceChildren(page)
  send({ type: 'protected' })
  return { open: () => location.reload(), save() {} }
}

async function start(file) {
  const kind = kindOf(file.name)
  if (!kind) throw new Error(t('지원하지 않는 형식입니다: {name}', { name: file.name }))
  const reason = protection(file.bytes)
  // Word and Excel files with a password ask for it in their own editors.
  if (reason === 'label' || (reason && kind.app === 'deckcraft')) {
    status.style.display = 'none'
    return showProtected(file, reason)
  }
  const editor = await (kind.app === 'drawio' ? drawio(file) : kind.app === 'rhwp' ? rhwp(file) : canvasEditor(kind, file))
  status.style.display = 'none'
  const inside = stage.querySelector(':scope > iframe:not(#preview)')
  if (inside) passKeys(inside.contentWindow, send)
  return editor
}

window.addEventListener('message', async (event) => {
  if (event.source !== window.parent) return
  parentOrigin ??= event.origin
  if (event.origin !== parentOrigin) return
  const { type, name, bytes } = event.data ?? {}
  try {
    if (type === 'open') {
      const file = { name, bytes }
      if (current) (await current).open(file)
      else await (current = start(file))
    } else if (type === 'save' && current) {
      ;(await current).save()
    }
  } catch (error) {
    fail(error?.message ?? error)
  }
})
passKeys(window, send)
window.parent.postMessage({ type: 'loaded' }, '*')
