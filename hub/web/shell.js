/** The window: left menu, tabs, home and app pages, search, options, and the bridge to the Rust side. */
import { KINDS, extensionOf, fileIcon, kindOf } from './formats.js'
import { LANGUAGES, applyTheme, language, locale, translatePage, translator } from './i18n.js'
import tables from './shell.strings.js'
import { drawIcons, h, icon, iconButton, menu } from './ui.js'

const t = translator(tables)
const $ = (selector) => document.querySelector(selector)
const main = $('#main')

const stored = (key, otherwise) => {
  try {
    return JSON.parse(localStorage.getItem(key)) ?? otherwise
  } catch {
    return otherwise
  }
}
const store = (key, value) => localStorage.setItem(key, JSON.stringify(value))

const TEAMS = [
  { id: 'activity', label: '알림', icon: 'notifications' },
  { id: 'chat', label: '채팅', icon: 'chat_bubble' },
  { id: 'teams', label: '팀', icon: 'group' },
  { id: 'calendar', label: '일정', icon: 'calendar_month' },
]
const HOME = { id: 'home', label: '홈', icon: 'home' }

/** @type {{ id: number, path: string, title: string, kind: object, modified?: string, dirty: boolean, frame: HTMLIFrameElement, saved?: () => void }[]} */
let tabs = []
/** What fills the work area: 'home', a Teams view, a format, or 'document'. */
let place = 'home'
let current = null
let beside = null
let docked = stored('dock', false)
let unread = { activity: 0, chat: 0, teams: 0 }
/** Left menu entries the user switched off. */
let hiddenApps = new Set(stored('hiddenApps', []))
let nextId = 1

// Rust side

const api = async (name, { query = {}, body } = {}) => {
  const response = await fetch(`/api/${name}?${new URLSearchParams(query)}`, body === undefined ? {} : { method: 'POST', body })
  if (!response.ok && response.status !== 409) throw new Error((await response.text()) || response.statusText)
  return response
}
const post = (name, query, body = '') => api(name, { query, body }).then((response) => response.json())
const tellWindow = (message) => window.ipc?.postMessage(message)
const nameOf = (path) => path.split(/[\\/]/).pop()
const folderOf = (path) => path.slice(0, -nameOf(path).length - 1)
const samePath = (a, b) => a.toLowerCase() === b.toLowerCase()

let noticeTimer
function notice(text, { error = false, action } = {}) {
  const bar = $('#notice')
  bar.replaceChildren(text, ...(action ? [h('button', { textContent: action[0], style: 'text-decoration: underline', click: action[1] })] : []))
  bar.classList.toggle('error', error)
  bar.hidden = false
  clearTimeout(noticeTimer)
  noticeTimer = setTimeout(() => (bar.hidden = true), error ? 12000 : 4000)
}
const attempt = (work) => async (...args) => {
  try {
    return await work(...args)
  } catch (error) {
    notice(error.message, { error: true })
  }
}

/** Asks with a row of buttons; answers the chosen value, or '' for Escape. The last button is the main one. */
function ask(title, text, choices) {
  const dialog = $('#ask')
  dialog.querySelector('h2').textContent = title
  dialog.querySelector('p').textContent = text
  dialog.querySelector('.actions').replaceChildren(
    ...choices.map(([value, label], index) =>
      h(`button.button${index === choices.length - 1 ? '.primary' : ''}`, { value, textContent: label, autofocus: index === choices.length - 1 }),
    ),
  )
  dialog.returnValue = ''
  dialog.showModal()
  return new Promise((resolve) => dialog.addEventListener('close', () => resolve(dialog.returnValue), { once: true }))
}

// Left menu

const appLabel = (kind) => t(kind.short ?? kind.label)

function drawRail() {
  const button = (entry, picture, label) =>
    h(
      `button${place === entry.id ? '.on' : ''}`,
      { type: 'button', title: t(entry.label), 'aria-current': String(place === entry.id), click: () => go(entry.id) },
      picture,
      label,
      unread[entry.id] > 0 && h('span.badge', { textContent: unread[entry.id] > 99 ? '99+' : unread[entry.id] }),
    )
  const visible = (entry) => !hiddenApps.has(entry.id)
  const apps = KINDS.filter(visible)
  const shape = (kind) => {
    const picture = icon(`app-${kind.id}`)
    picture.style.color = `var(--ink-${kind.id})`
    return picture
  }
  $('#places').replaceChildren(
    ...[HOME, ...TEAMS.filter(visible)].map((entry) => button(entry, icon(entry.icon), t(entry.label))),
    ...(apps.length ? [h('hr')] : []),
    ...apps.map((kind) => button(kind, shape(kind), appLabel(kind))),
  )
}

/** The user's choice to hide app names; a narrow window hides them whatever the choice. */
let iconsOnly = stored('iconsOnly', false)
const narrow = matchMedia('(max-width: 1020px)')

function drawNames() {
  document.body.classList.toggle('compact', iconsOnly || narrow.matches)
  const label = t(iconsOnly ? '앱 이름 표시' : '앱 이름 숨기기')
  const button = $('#names')
  button.hidden = narrow.matches
  button.title = label
  button.ariaLabel = label
  button.replaceChildren(icon(iconsOnly ? 'left_panel_open' : 'left_panel_close'))
}

function toggleNames() {
  iconsOnly = !iconsOnly
  store('iconsOnly', iconsOnly)
  drawNames()
}

function go(id) {
  place = id
  layout()
  if (TEAMS.some((view) => view.id === id)) showTeams(id)
  else drawPage()
}

// Work area

function layout() {
  const teams = TEAMS.some((view) => view.id === place)
  const document_ = place === 'document'
  const two = document_ && beside !== null && tabs.length > 1
  const dockShown = docked && !teams
  main.classList.toggle('two', two)
  main.classList.toggle('docked', dockShown)
  const put = (element, column) => {
    element.classList.toggle('away', column === null)
    element.inert = column === null
    if (column !== null) element.style.gridArea = `1 / ${column}`
  }
  put($('#page'), teams || document_ ? null : 1)
  for (const tab of tabs) put(tab.frame, !document_ ? null : tab === current ? 1 : two && tab === beside ? 2 : null)
  if (teamsFrames.full) put(teamsFrames.full, teams ? 1 : null)
  if (teamsFrames.panel) put(teamsFrames.panel, dockShown ? (two ? 3 : 2) : null)
  if (dockShown) teamsFrame('panel')

  $('#tabs').replaceChildren(...tabs.map(tabButton))
  $('#split').disabled = tabs.length < 2
  $('#split').classList.toggle('on', two)
  $('#dock').classList.toggle('on', dockShown)
  document.title = document_ && current ? `${current.title} - Rusty Office` : 'Rusty Office'
  drawRail()
  store('dock', docked)
  store('tabs', { paths: tabs.map((tab) => tab.path), current: document_ ? current?.path : null, beside: beside?.path })
}

function tabButton(tab) {
  const on = place === 'document' && (tab === current || tab === beside)
  return h(
    `div.tab${on ? '.on' : ''}${tab.dirty ? '.dirty' : ''}`,
    {
      auxclick: attempt((event) => event.button === 1 && close(tab)),
      contextmenu: (event) => {
        event.preventDefault()
        tabMenu(event.currentTarget, tab)
      },
    },
    h(
      'button.open',
      { type: 'button', role: 'tab', title: tab.path, 'aria-selected': String(on), click: () => show(tab) },
      h('img', { src: fileIcon(tab.kind), alt: '' }),
      h('span', { textContent: tab.title }),
    ),
    h('button.close.icon-button', { type: 'button', title: t('닫기'), 'aria-label': `${tab.title} ${t('닫기')}`, click: attempt(() => close(tab)) }, icon('close')),
  )
}

function tabMenu(anchor, tab) {
  menu(anchor, [
    ['save', t('저장'), attempt(() => save(tab))],
    ['right_panel_open', t('옆에 나란히 보기'), () => showBeside(tab)],
    ['folder_open', t('폴더에서 보기'), attempt(() => post('reveal', { path: tab.path }))],
    null,
    ['close', t('닫기'), attempt(() => close(tab))],
    ['filter_none', t('다른 탭 모두 닫기'), attempt(async () => {
      for (const other of tabs.filter((candidate) => candidate !== tab)) await close(other)
    })],
  ])
}

function show(tab) {
  if (tab === beside && place === 'document') {
    tab.frame.focus()
    return
  }
  if (tab === beside) beside = null
  current = tab
  place = 'document'
  layout()
  tab.frame.focus()
}

function showBeside(tab) {
  if (tab === current) current = tabs.find((other) => other !== tab) ?? null
  beside = current ? tab : null
  current ??= tab
  place = 'document'
  layout()
}

function newFrame(source, title) {
  const frame = h('iframe', { src: source, title })
  frame.allow = 'clipboard-read; clipboard-write'
  main.append(frame)
  return frame
}

const pageAddress = (page, options = {}) => `${page}?${new URLSearchParams({ lang: language, ...options })}`

async function openFile(path, { nextTo = false } = {}) {
  const kind = kindOf(path)
  if (!kind) throw new Error(t('지원하지 않는 형식입니다: {name}', { name: nameOf(path) }))
  let tab = tabs.find((candidate) => samePath(candidate.path, path))
  if (!tab) {
    const title = nameOf(path)
    tab = { id: nextId++, path, title, kind, dirty: false, frame: newFrame(pageAddress('editor.html', { embedded: 1, name: title }), title) }
    tabs.push(tab)
    remember(path)
  }
  if (nextTo && current && tab !== current) showBeside(tab)
  else show(tab)
}

/** Asks the editor for the document; resolves once it is on disk. */
async function save(tab) {
  if (tab.protected) return
  const done = new Promise((resolve) => (tab.saved = resolve))
  tab.frame.contentWindow.postMessage({ type: 'save' }, location.origin)
  const late = new Promise((_, reject) => setTimeout(() => reject(new Error(t('{name}: 저장이 끝나지 않았습니다', { name: tab.title }))), 30000))
  await Promise.race([done, late])
}

/** Answers whether the tab may go away. */
async function settle(tab) {
  if (!tab.dirty) return true
  show(tab)
  const answer = await ask(t('저장할까요?'), t('{name}에 저장하지 않은 내용이 있습니다.', { name: tab.title }), [
    ['', t('취소')],
    ['discard', t('저장 안 함')],
    ['save', t('저장')],
  ])
  if (answer === 'save') await save(tab)
  return answer === 'discard' || (answer === 'save' && !tab.dirty)
}

const settleAll = async () => {
  for (const tab of tabs.filter((candidate) => candidate.dirty)) if (!(await settle(tab))) return false
  return true
}

async function close(tab) {
  if (!(await settle(tab))) return
  const at = tabs.indexOf(tab)
  tab.frame.remove()
  tabs = tabs.filter((other) => other !== tab)
  if (tab === beside) beside = null
  if (tab === current) {
    current = beside ?? tabs[Math.min(at, tabs.length - 1)] ?? null
    beside = null
  }
  if (place === 'document' && !current) go('home')
  else layout()
}

async function storeDocument(tab, message) {
  const path = message.copy ? await post('pick-save', { name: message.name }) : tab.path
  if (!path) return
  const write = (check) => api('write', { query: { path, ...check }, body: message.bytes })
  let response = await write(!message.copy && tab.modified ? { modified: tab.modified } : {})
  if (response.status === 409) {
    const answer = await ask(t('파일이 바뀌었습니다'), t('다른 프로그램이 {name} 파일을 바꿨습니다. 덮어쓸까요?', { name: tab.title }), [
      ['', t('취소')],
      ['overwrite', t('덮어쓰기')],
    ])
    if (answer !== 'overwrite') {
      setDirty(tab, true)
      return tab.saved?.()
    }
    response = await write({})
  }
  if (message.copy) return notice(t('저장했습니다: {name}', { name: path }), { action: [t('열기'), attempt(() => openFile(path))] })
  tab.modified = await response.text()
  setDirty(tab, false)
  tab.saved?.()
  notice(t('저장했습니다: {name}', { name: tab.title }))
}

function setDirty(tab, dirty) {
  if (tab.dirty === dirty) return
  tab.dirty = dirty
  layout()
}

// Teams

/** One frame for the whole area and one for the panel beside a document. */
const teamsFrames = { full: null, panel: null }
const teamsReady = new Set()

function teamsFrame(name, view = 'chat') {
  if (!teamsFrames[name]) {
    const frame = newFrame(pageAddress('teams.html', { view, ...(name === 'panel' ? { panel: 1 } : {}) }), 'Teams')
    frame.classList.add('teams', name)
    teamsFrames[name] = frame
    layout()
  }
  return teamsFrames[name]
}

const tellTeams = (frame, message) => frame && teamsReady.has(frame) && frame.contentWindow.postMessage(message, location.origin)

/** Messages for a page that is still loading wait until it is ready. */
const waitingForTeams = new Map()
function askTeams(name, message) {
  const frame = teamsFrame(name, message.view)
  if (!tellTeams(frame, message)) waitingForTeams.set(frame, [...(waitingForTeams.get(frame) ?? []), message])
}
const showTeams = (view, conversation) => askTeams('full', { type: 'show', view, conversation })

function toggleDock() {
  docked = !(docked && main.classList.contains('docked'))
  if (docked && TEAMS.some((view) => view.id === place)) return current ? show(current) : go('home')
  layout()
}

const answers = new Map()
/** Chats, channels and messages that match, or nothing when Teams does not answer in time. */
function searchTeams(text) {
  const frame = [teamsFrames.full, teamsFrames.panel].find((candidate) => teamsReady.has(candidate))
  if (!frame) return Promise.resolve([])
  const id = nextId++
  tellTeams(frame, { type: 'query', id, text })
  return new Promise((resolve) => {
    answers.set(id, resolve)
    setTimeout(() => answers.delete(id) && resolve([]), 3000)
  })
}

// Recent files

const MAX_RECENT = 60
const recents = () => stored('recents', [])
const saveRecents = (list) => store('recents', list.filter((item, index) => index < MAX_RECENT || item.star))

function remember(path) {
  const known = recents().find((item) => samePath(item.path, path))
  saveRecents([{ star: false, ...known, path }, ...recents().filter((item) => !samePath(item.path, path))])
}
const forget = (path) => saveRecents(recents().filter((item) => !samePath(item.path, path)))
const star = (path) => {
  if (!recents().some((item) => samePath(item.path, path))) saveRecents([...recents(), { path, star: false }])
  saveRecents(recents().map((item) => (samePath(item.path, path) ? { ...item, star: !item.star } : item)))
}

const clock = new Intl.DateTimeFormat(locale, { hour: 'numeric', minute: '2-digit' })
const shortDate = new Intl.DateTimeFormat(locale, { month: 'short', day: 'numeric' })
const longDate = new Intl.DateTimeFormat(locale, { year: 'numeric', month: 'short', day: 'numeric' })

function when(milliseconds) {
  const date = new Date(milliseconds)
  const midnight = new Date().setHours(0, 0, 0, 0)
  if (date >= midnight) return `${t('오늘')} ${clock.format(date)}`
  if (date >= midnight - 86400000) return `${t('어제')} ${clock.format(date)}`
  return (date.getFullYear() === new Date().getFullYear() ? shortDate : longDate).format(date)
}

const bytes = (size) => (size < 1024 ? `${size} B` : size < 1048576 ? `${Math.round(size / 1024)} KB` : `${(size / 1048576).toFixed(1)} MB`)

// Home and app pages

const GROUPS = [['all', '전체'], ['document', '문서'], ['sheet', '표'], ['slides', '발표'], ['drawing', '그림']]
const SOURCES = [['recent', '최근'], ['star', '즐겨찾기'], ['folder', '폴더'], ['teams', 'Teams에서 받은 파일']]
let group = 'all'
let source = 'recent'
let folder = stored('folder', null)
let downloads = null

/** The files of the chosen source as `{ path, folder?, size, modified, star, missing }`. */
async function files() {
  const stars = new Set(recents().filter((item) => item.star).map((item) => item.path.toLowerCase()))
  if (source === 'recent' || source === 'star') {
    const list = recents().filter((item) => source === 'recent' || item.star)
    const facts = await post('stat', {}, JSON.stringify(list.map((item) => item.path)))
    return list.map((item, index) => ({ ...item, ...(facts[index] ?? { missing: true }) }))
  }
  const root = source === 'teams' ? downloads : folder
  if (!root) return []
  const entries = await (await api('list', { query: { path: root } })).json()
  const list = entries.filter((entry) => (entry.folder ? source === 'folder' : kindOf(entry.name)))
  if (source === 'teams') list.sort((a, b) => b.modified - a.modified)
  return list.map((entry) => ({ ...entry, star: stars.has(entry.path.toLowerCase()) }))
}

const pills = (choices, chosen, choose) =>
  choices.map(([id, label]) => h('button.pill', { type: 'button', textContent: t(label), 'aria-pressed': String(id === chosen), click: () => choose(id) }))

let drawing = 0
async function drawPage() {
  if (place === 'document' || TEAMS.some((view) => view.id === place)) return
  const mine = ++drawing
  const kind = KINDS.find((candidate) => candidate.id === place)
  const openButton = h(kind ? 'button.button' : 'button.button.primary', { type: 'button', click: attempt(() => pickFile(kind)) }, icon('folder_open'), t('파일 열기'))
  const redraw = (change) => (id) => {
    change(id)
    drawPage()
  }
  const head = kind
    ? [
        h(
          'div.title',
          {},
          h('img', { src: fileIcon(kind), alt: '' }),
          h('h1', { textContent: t(kind.label) }),
          h('span.grow'),
          openButton,
          kind.create && h('button.button.primary', { type: 'button', click: attempt(() => createFile(kind)) }, icon('add'), t('새 문서')),
        ),
      ]
    : [
        h('div.title', {}, h('h1', { textContent: t('새 문서') }), h('span.grow'), openButton),
        h(
          'div.make',
          {},
          ...KINDS.filter((candidate) => candidate.create).map((candidate) =>
            h('button', { type: 'button', click: attempt(() => createFile(candidate)) }, h('img', { src: fileIcon(candidate), alt: '' }), t(candidate.label)),
          ),
        ),
      ]
  const filters = h(
    'div.filters',
    {},
    ...pills(SOURCES, source, redraw((id) => (source = id))),
    h('span.grow'),
    ...(kind ? [] : pills(GROUPS, group, redraw((id) => (group = id)))),
  )
  let list = []
  try {
    list = await files()
  } catch (error) {
    notice(error.message, { error: true })
  }
  if (mine !== drawing) return
  const shown = list.filter((file) => file.folder || (kind ? kindOf(file.path) === kind : group === 'all' || kindOf(file.path)?.group === group))
  $('#page').replaceChildren(...head, filters, ...(source === 'folder' ? [folderBar()] : []), shown.length ? table(shown) : h('p.nothing', { textContent: t(EMPTY[source]) }))
}

const EMPTY = {
  recent: '아직 연 파일이 없습니다. 새 문서를 만들거나 파일을 여세요.',
  star: '파일 줄의 별을 누르면 여기에 모입니다.',
  folder: '이 폴더에는 열 수 있는 파일이 없습니다.',
  teams: 'Teams에서 연 첨부 파일이 여기에 모입니다.',
}

function enterFolder(path) {
  folder = path
  store('folder', path)
  drawPage()
}

function folderBar() {
  const pick = attempt(async () => {
    const path = await post('pick-folder')
    if (path) enterFolder(path)
  })
  const up = folder && folderOf(folder)
  return h(
    'div.filters',
    { style: 'position: static' },
    iconButton('arrow_upward', t('상위 폴더'), () => enterFolder(up.endsWith(':') ? `${up}\\` : up), { disabled: !up || up === folder }),
    h('span.quiet', { textContent: folder ?? t('폴더를 고르세요.') }),
    h('span.grow'),
    h('button.button', { type: 'button', textContent: t('폴더 고르기'), click: pick }),
  )
}

function table(list) {
  const row = (file) => {
    const name = nameOf(file.path)
    const open = attempt(() => (file.folder ? enterFolder(file.path) : openFile(file.path)))
    const picture = file.folder ? icon('folder') : h('img', { src: fileIcon(kindOf(file.path)), alt: '' })
    const toggle = () => {
      star(file.path)
      drawPage()
    }
    const more = iconButton('more_horiz', t('더 보기'), () =>
      menu(more, [
        ['right_panel_open', t('옆에 나란히 보기'), attempt(() => openFile(file.path, { nextTo: true }))],
        ['folder_open', t('폴더에서 보기'), attempt(() => post('reveal', { path: file.path }))],
        ['content_copy', t('경로 복사'), attempt(() => navigator.clipboard.writeText(file.path))],
        ...(source === 'recent' ? [null, ['close', t('목록에서 빼기'), () => (forget(file.path), drawPage())]] : []),
      ]),
    )
    return h(
      `tr${file.missing ? '.missing' : ''}`,
      {},
      h('td', {}, h('button.name', { type: 'button', title: file.path, click: open }, picture, h('span', { textContent: name }))),
      h('td.place', { textContent: folderOf(file.path), title: folderOf(file.path) }),
      h('td.when', { textContent: file.missing ? t('파일 없음') : file.modified ? when(file.modified) : '' }),
      h('td.size', { textContent: file.folder || file.missing ? '' : bytes(file.size) }),
      h(
        'td.act',
        {},
        !file.folder && iconButton(file.star ? 'star_fill' : 'star', file.star ? t('즐겨찾기 해제') : t('즐겨찾기'), toggle, { className: `icon-button${file.star ? ' on' : ''}` }),
        !file.folder && more,
      ),
    )
  }
  const heads = [['', '이름'], ['place', '위치'], ['when', '수정'], ['size', '크기'], ['act', '']]
  return h('table.files', {}, h('thead', {}, h('tr', {}, ...heads.map(([name, label]) => h('th', { className: name, textContent: label && t(label) })))), h('tbody', {}, ...list.map(row)))
}

async function pickFile(kind) {
  const path = await post('pick-file', { extensions: (kind ? kind.extensions : KINDS.flatMap((candidate) => candidate.extensions)).join(',') })
  if (path) await openFile(path)
}

async function createFile(kind, name = t('새 문서')) {
  const path = await post('pick-save', { name: `${name}.${kind.extensions[0]}` })
  if (!path) return
  await post('new', { path })
  await openFile(path)
}

function newMenu(anchor) {
  menu(anchor, [
    ...KINDS.filter((kind) => kind.create).map((kind) => [h('img', { src: fileIcon(kind), alt: '' }), t(kind.label), attempt(() => createFile(kind))]),
    null,
    ['folder_open', t('파일 열기'), attempt(() => pickFile())],
  ])
}

// Options

function showOptions() {
  const dialog = $('#options')
  const segments = (choices, chosen, choose) =>
    h('div.segments', { role: 'group' }, ...choices.map(([id, label]) => h('button', { type: 'button', textContent: label, 'aria-pressed': String(id === chosen), click: () => choose(id) })))
  const toggle = (entry, picture) =>
    h(
      'label',
      {},
      picture,
      t(entry.label),
      h('input', {
        type: 'checkbox',
        role: 'switch',
        checked: !hiddenApps.has(entry.id),
        change: (event) => {
          if (event.target.checked) hiddenApps.delete(entry.id)
          else hiddenApps.add(entry.id)
          store('hiddenApps', [...hiddenApps])
          drawRail()
        },
      }),
    )
  const inked = (kind) => {
    const picture = icon(`app-${kind.id}`)
    picture.style.color = `var(--ink-${kind.id})`
    return picture
  }
  const chooseLanguage = attempt(async (id) => {
    if (id === language) return
    dialog.close()
    // The editors read the language when they start, so everything opens again.
    if (!(await settleAll())) return
    localStorage.setItem('language', id)
    location.reload()
  })
  const chooseTheme = (id) => {
    localStorage.setItem('theme', id)
    applyTheme()
    tellWindow(`theme:${id}`)
    showOptions()
  }
  dialog.replaceChildren(
    h('header', {}, h('h2', { textContent: t('설정') }), iconButton('close', t('닫기'), () => dialog.close())),
    h('section', {}, h('h3', { textContent: t('언어') }), segments(LANGUAGES, language, chooseLanguage)),
    h(
      'section',
      {},
      h('h3', { textContent: t('화면 색') }),
      segments([['auto', t('Windows 설정')], ['light', t('밝게')], ['dark', t('어둡게')]], localStorage.getItem('theme') ?? 'auto', chooseTheme),
    ),
    h(
      'section',
      {},
      h('h3', { textContent: t('왼쪽 메뉴에 표시할 앱') }),
      h('p.quiet', { textContent: t('꺼도 파일은 열 수 있습니다. 메뉴에서만 사라집니다.') }),
      h('div.switches', {}, ...TEAMS.map((entry) => toggle(entry, icon(entry.icon))), ...KINDS.map((kind) => toggle(kind, inked(kind)))),
    ),
  )
  if (!dialog.open) dialog.showModal()
}

// Search

const matches = (text, query) => text.toLowerCase().includes(query.toLowerCase())

function commands() {
  return [
    ...[HOME, ...TEAMS, ...KINDS].map((entry) => ({ icon: entry.icon ?? `app-${entry.id}`, title: t('{name} 화면', { name: t(entry.label) }), run: () => go(entry.id) })),
    ...KINDS.filter((kind) => kind.create).map((kind) => ({ icon: 'add', title: t('새 {name} 문서', { name: t(kind.label) }), run: attempt(() => createFile(kind)) })),
    { icon: 'folder_open', title: t('파일 열기'), run: attempt(() => pickFile()) },
    { icon: 'right_panel_open', title: t('문서 옆에 채팅 열기'), run: toggleDock },
    { icon: 'settings', title: t('설정'), run: showOptions },
  ]
}

async function find(query) {
  const open = tabs.map((tab) => ({ image: fileIcon(tab.kind), title: tab.title, detail: t('열려 있음'), run: () => show(tab), beside: () => showBeside(tab) }))
  const closed = recents()
    .filter((item) => !tabs.some((tab) => samePath(tab.path, item.path)) && kindOf(item.path))
    .map((item) => ({
      image: fileIcon(kindOf(item.path)),
      title: nameOf(item.path),
      detail: folderOf(item.path),
      run: attempt(() => openFile(item.path)),
      beside: attempt(() => openFile(item.path, { nextTo: true })),
    }))
  const files = { title: t('파일'), items: [...open, ...closed].filter((item) => matches(item.title, query)).slice(0, 6) }
  const known = commands().filter((item) => matches(item.title, query))
  if (!query) return [files, { title: t('명령'), items: known.slice(0, 8) }]
  const made = [
    { icon: 'add', title: t('“{name}” 이름으로 새 문서 만들기', { name: query }), step: () => newDocumentSteps(query) },
    { icon: 'calendar_add_on', title: t('“{name}” 일정 만들기', { name: query }), run: () => (go('calendar'), askTeams('full', { type: 'newEvent', subject: query, view: 'calendar' })) },
  ]
  return [files, { title: t('명령'), items: [...known.slice(0, 5), ...made] }]
}

const newDocumentSteps = (name) => [
  { title: t('형식 고르기'), items: KINDS.filter((kind) => kind.create).map((kind) => ({ image: fileIcon(kind), title: t(kind.label), run: attempt(() => createFile(kind, name)) })) },
]

function teamsHits(hits) {
  const item = (hit) => ({
    icon: { chat: 'chat_bubble', channel: 'tag', message: 'mode_comment' }[hit.kind],
    title: hit.title,
    detail: hit.detail,
    run: () => {
      place = hit.kind === 'channel' ? 'teams' : 'chat'
      layout()
      showTeams(place, hit.id)
    },
  })
  return [
    { title: t('채팅과 채널'), items: hits.filter((hit) => hit.kind !== 'message').map(item) },
    { title: t('메시지'), items: hits.filter((hit) => hit.kind === 'message').map(item) },
  ]
}

function showPalette() {
  const dialog = $('#palette')
  if (dialog.open) return
  let items = []
  let at = 0
  let turn = 0
  const results = h('div.results', { role: 'listbox' })
  const input = h('input', { placeholder: t('파일, 채팅, 명령 찾기'), 'aria-label': t('검색') })

  const highlight = (text) => {
    const query = input.value.trim()
    const from = query ? text.toLowerCase().indexOf(query.toLowerCase()) : -1
    return from < 0 ? [text] : [text.slice(0, from), h('mark', { textContent: text.slice(from, from + query.length) }), text.slice(from + query.length)]
  }
  const mark = (next) => {
    at = Math.max(0, Math.min(items.length - 1, next))
    results.querySelectorAll('.hit').forEach((element, index) => {
      element.classList.toggle('on', index === at)
      element.ariaSelected = String(index === at)
      if (index === at) element.scrollIntoView({ block: 'nearest' })
    })
  }
  const draw = (sections) => {
    items = sections.flatMap((section) => section.items)
    let index = 0
    results.replaceChildren(
      ...sections
        .filter((section) => section.items.length)
        .flatMap((section) => [
          h('h3', { textContent: section.title }),
          ...section.items.map((item) => {
            const mine = index++
            return h(
              'button.hit',
              { type: 'button', role: 'option', tabIndex: -1, pointermove: () => at !== mine && mark(mine), click: () => choose(item) },
              item.image ? h('img', { src: item.image, alt: '' }) : icon(item.icon),
              h('span.words', {}, ...highlight(item.title)),
              h('span.quiet', { textContent: item.detail ?? '' }),
            )
          }),
        ]),
      ...(items.length ? [] : [h('p.nothing', { textContent: t('찾은 것이 없습니다.') })]),
    )
    mark(0)
  }
  const choose = (item, nextTo) => {
    if (!item) return
    if (item.step) {
      turn++
      input.value = ''
      return draw(item.step())
    }
    dialog.close()
    if (nextTo && item.beside) item.beside()
    else item.run()
  }
  const search = async () => {
    const mine = ++turn
    const query = input.value.trim()
    const [files, own] = await find(query)
    if (mine !== turn) return
    draw([files, own])
    if (!query) return
    const hits = await searchTeams(query)
    if (mine === turn && hits.length) draw([files, ...teamsHits(hits), own])
  }
  input.addEventListener('input', search)
  dialog.onkeydown = (event) => {
    if (event.isComposing) return
    if (event.key === 'ArrowDown') mark(at + 1)
    else if (event.key === 'ArrowUp') mark(at - 1)
    else if (event.key === 'Enter') choose(items[at], event.ctrlKey)
    else return
    event.preventDefault()
  }
  dialog.onclick = (event) => event.target === dialog && dialog.close()
  dialog.replaceChildren(
    h('div.query', {}, icon('search'), input, h('kbd', { textContent: 'Esc' })),
    results,
    h('footer', {}, h('span', { textContent: t('↑↓ 이동') }), h('span', { textContent: t('Enter 열기') }), h('span', { textContent: t('Ctrl+Enter 옆에 열기') })),
  )
  dialog.showModal()
  input.focus()
  search()
}

// Window frame and shortcuts

$('#strip').addEventListener('pointerdown', (event) => {
  if (event.button !== 0 || event.target.closest('button, .tab')) return
  tellWindow(event.detail === 2 ? 'maximize' : 'drag')
})
$('#strip').addEventListener('dblclick', (event) => event.target.closest('button, .tab') || tellWindow('maximize'))
for (const button of document.querySelectorAll('[data-window]')) button.addEventListener('click', () => tellWindow(button.dataset.window))
for (const edge of ['n', 's', 'w', 'e', 'nw', 'ne', 'sw', 'se']) {
  document.body.append(h(`div.edge.${edge}`, { pointerdown: () => tellWindow(`resize-${edge}`) }))
}

$('#new-tab').addEventListener('click', () => newMenu($('#new-tab')))
$('#find').addEventListener('click', showPalette)
$('#settings').addEventListener('click', showOptions)
$('#names').addEventListener('click', toggleNames)
narrow.addEventListener('change', drawNames)
$('#dock').addEventListener('click', toggleDock)
$('#split').addEventListener('click', () => {
  if (main.classList.contains('two')) {
    beside = null
    return layout()
  }
  const other = tabs.findLast((tab) => tab !== current)
  if (current && other) showBeside(other)
})

/** The page and every frame of ours share these keys. */
function shortcut(event) {
  if (!event.ctrlKey || event.altKey) return
  const key = event.key.toLowerCase()
  const turnTab = (step) => tabs.length && show(tabs[(tabs.indexOf(current) + step + tabs.length) % tabs.length])
  const actions = {
    k: showPalette,
    o: attempt(() => pickFile()),
    n: () => newMenu($('#new-tab')),
    w: attempt(() => place === 'document' && current && close(current)),
    tab: () => turnTab(event.shiftKey ? -1 : 1),
    s: attempt(() => place === 'document' && current && save(current)),
  }
  // A document's own Ctrl+S, Ctrl+N and Ctrl+K stay with its editor.
  if (event.view !== window && !['w', 'tab', 'o'].includes(key)) return
  if (!actions[key]) return
  event.preventDefault()
  event.stopPropagation()
  actions[key]()
}
window.addEventListener('keydown', shortcut)

// Messages from the frames and from Rust

const FROM_TEAMS = {
  loaded(frame) {
    frame.contentWindow.postMessage({ type: 'hello' }, location.origin)
    teamsReady.add(frame)
    for (const message of waitingForTeams.get(frame) ?? []) tellTeams(frame, message)
    waitingForTeams.delete(frame)
  },
  teams: (_, message) => api('teams', { body: JSON.stringify(message.request) }),
  openUrl: (_, message) => post('open-url', { url: message.url }),
  async openFile(frame, message) {
    const path = await (await api('download', { query: { name: message.name }, body: message.bytes })).json()
    if (kindOf(path)) await openFile(path)
    else notice(t('내려받았습니다: {name}', { name: message.name }), { action: [t('폴더에서 보기'), attempt(() => post('reveal', { path }))] })
    // Reading a file from a chat goes on beside the chat.
    if (frame === teamsFrames.full && kindOf(path) && !docked) toggleDock()
  },
  unread(_, message) {
    unread = { activity: message.activity, chat: message.chats, teams: message.teams }
    drawRail()
  },
  /** The page changed to another view by itself. */
  view(frame, message) {
    if (frame !== teamsFrames.full) return
    place = message.view
    layout()
  },
  answer(_, message) {
    answers.get(message.id)?.(message.results)
    answers.delete(message.id)
  },
  palette: showPalette,
  expandPanel(_, message) {
    docked = false
    place = 'chat'
    layout()
    showTeams('chat', message.conversation)
  },
  closePanel() {
    docked = false
    layout()
  },
}

const FROM_EDITOR = {
  async loaded(tab) {
    const response = await api('read', { query: { path: tab.path } })
    tab.modified = response.headers.get('x-modified')
    const bytes = await response.arrayBuffer()
    tab.frame.contentWindow.postMessage({ type: 'open', name: tab.title, bytes }, location.origin, [bytes])
    tab.frame.contentWindow.addEventListener('keydown', shortcut, true)
  },
  save: storeDocument,
  dirty: (tab, message) => setDirty(tab, message.dirty),
  protected: (tab) => (tab.protected = true),
  openOutside: (tab) => post('open-outside', { path: tab.path }),
  reveal: (tab) => post('reveal', { path: tab.path }),
  failed: (tab, message) => notice(`${tab.title}: ${message.error}`, { error: true }),
  palette: showPalette,
}

window.addEventListener('message', attempt(async (event) => {
  if (event.origin !== location.origin) return
  const { type } = event.data ?? {}
  const frame = Object.values(teamsFrames).find((candidate) => candidate?.contentWindow === event.source)
  if (frame) return FROM_TEAMS[type]?.(frame, event.data)
  const tab = tabs.find((candidate) => candidate.frame.contentWindow === event.source)
  if (tab) return FROM_EDITOR[type]?.(tab, event.data)
}))

window.hub = {
  teams: (message) => Object.values(teamsFrames).forEach((frame) => tellTeams(frame, { type: 'teams', message })),
  maximized: (on) => document.documentElement.classList.toggle('maximized', on),
  closing: attempt(async () => {
    if (await settleAll()) await post('quit')
  }),
}

window.addEventListener('focus', () => drawPage())

translatePage(t)
drawIcons()
drawNames()
tellWindow(`theme:${localStorage.getItem('theme') ?? 'auto'}`)
attempt(async () => {
  const start = await post('start')
  downloads = start.downloads
  const last = stored('tabs', {})
  // Files from the command line open once, not again after a change of language.
  if (sessionStorage.getItem('started')) start.files = []
  sessionStorage.setItem('started', '1')
  go('home')
  for (const path of start.files.length ? [] : (last.paths ?? [])) {
    const [found] = await post('stat', {}, JSON.stringify([path]))
    if (found) await attempt(openFile)(path)
  }
  for (const path of start.files) await attempt(openFile)(path)
  const tabOf = (path) => tabs.find((tab) => path && samePath(tab.path, path))
  if (!start.files.length) {
    const [shown, side] = [tabOf(last.current), tabOf(last.beside)]
    if (!shown) go('home')
    else {
      beside = null
      show(shown)
      if (side && side !== shown) showBeside(side)
    }
  }
  // Loaded in the background: the unread counts and the search need it.
  if (TEAMS.some((view) => !hiddenApps.has(view.id))) teamsFrame('full')
})()
