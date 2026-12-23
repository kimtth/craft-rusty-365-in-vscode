/** Teams chats, channels and calendar. All data comes from the Teams service through the framing page. */
import { h, icon, iconButton, drawIcons, menu } from './ui.js'
import { locale, translator, translatePage } from './i18n.js'
import strings from './teams.strings.js'
import { passKeys } from './keys.js'

const t = translator(strings)
const $ = (selector) => document.querySelector(selector)
const query = new URLSearchParams(location.search)
const inPanel = query.get('panel') === '1'
const PAGE = 50
const QUICK = ['👍', '❤️', '😆']
const MORE_REACTIONS = [['😮', '놀랐어요'], ['😢', '슬퍼요'], ['😡', '화나요'], ['🎉', '축하해요'], ['🙏', '고마워요'], ['👀', '볼게요']]
const EMOJI = [
  '😀', '😂', '😊', '😍', '😎', '🤔', '😅', '😢', '😭', '😡', '🙏', '👍',
  '👏', '🙌', '💪', '🎉', '🔥', '✅', '❌', '⭐', '💡', '📌', '❤️', '👀',
]
const PALETTE = ['#255a83', '#0061b6', '#386483', '#286653', '#91502d', '#635933', '#994256', '#126778']
const PRESENCE = {
  Available: 'available', AvailableIdle: 'available', Away: 'away', BeRightBack: 'away',
  Busy: 'busy', BusyIdle: 'busy', DoNotDisturb: 'busy',
}

const clock = new Intl.DateTimeFormat(locale, { hour: 'numeric', minute: '2-digit' })
const shortDate = new Intl.DateTimeFormat(locale, { month: 'short', day: 'numeric' })
const longDate = new Intl.DateTimeFormat(locale, { year: 'numeric', month: 'short', day: 'numeric' })
const dayName = new Intl.DateTimeFormat(locale, { month: 'long', day: 'numeric', weekday: 'short' })
const moment = new Intl.DateTimeFormat(locale, { dateStyle: 'medium', timeStyle: 'short' })
const weekday = new Intl.DateTimeFormat(locale, { weekday: 'short' })
const monthDay = new Intl.DateTimeFormat(locale, { month: 'long', day: 'numeric' })
const hourName = new Intl.DateTimeFormat(locale, { hour: 'numeric' })

// Bridge. The framing page passes requests to the service, and every answer back to every Teams page.

const prefix = `${Math.random().toString(36).slice(2)}-`
const waiting = new Map()
let lastId = 0
// Messages leave this page only for the page that framed it.
let parentOrigin = null
const greeted = new Promise((resolve) => {
  window.addEventListener('message', function hello(event) {
    if (event.source !== window.parent || event.data?.type !== 'hello') return
    window.removeEventListener('message', hello)
    parentOrigin = event.origin
    resolve()
  })
})
const toParent = (message, transfer = []) => parentOrigin && window.parent.postMessage(message, parentOrigin, transfer)

function call(method, params = {}) {
  const id = prefix + ++lastId
  toParent({ type: 'teams', request: { id, method, params } })
  return new Promise((resolve, reject) => waiting.set(id, { resolve, reject }))
}

let errorTimer
const attempt = (work) => async (...args) => {
  try {
    const result = await work(...args)
    $('#error').hidden = true
    return result
  } catch (error) {
    $('#error').textContent = error.message
    $('#error').hidden = false
    clearTimeout(errorTimer)
    errorTimer = setTimeout(() => ($('#error').hidden = true), 8000)
  }
}

/** Shows a form; `submit` runs before it closes, so an error keeps what was typed. */
function dialog(title, fields, label, submit) {
  const form = $('#dialog form')
  const problem = h('p.error', { hidden: true })
  form.replaceChildren(
    h('h2', { textContent: title }),
    ...fields,
    problem,
    h(
      'div.actions',
      {},
      h('button.button', { type: 'button', textContent: t('닫기'), click: () => $('#dialog').close() }),
      label && h('button.button.primary', { textContent: label }),
    ),
  )
  form.onsubmit = async (event) => {
    event.preventDefault()
    try {
      await submit?.(new FormData(form))
      $('#dialog').close()
    } catch (error) {
      problem.textContent = error.message
      problem.hidden = false
    }
  }
  $('#dialog').showModal()
}

const labelled = (text, control) => h('label.labelled', {}, h('span', { textContent: text }), control)
const choices = (list) => list.map(([value, textContent]) => h('option', { value, textContent }))

// State

let me = null
let sidebar = { chats: [], teams: [] }
let presence = {}
let activity = []
let open = null
let limit = PAGE
let messages = []
let context = null
let mentions = []
let attachments = []
let important = false
let view = ['activity', 'teams', 'calendar'].includes(query.get('view')) ? query.get('view') : 'chat'
let listing = false
let reported = ''
const drafts = new Map()
const filters = new Set()
const collapsed = new Set(JSON.parse(localStorage.getItem('teams.collapsed') ?? '[]'))
const input = $('#input')

const startOfDay = (date) => new Date(date.getFullYear(), date.getMonth(), date.getDate())
const addDays = (date, days) => {
  const next = new Date(date)
  next.setDate(next.getDate() + days)
  return next
}
const isNarrow = () => inPanel || innerWidth < 640

// People: avatars and presence

const hash = (text) => [...text].reduce((sum, character) => (sum * 31 + character.codePointAt(0)) >>> 0, 7)
const colourOf = (name) => PALETTE[hash(name) % PALETTE.length]

function initials(name, person) {
  const text = name.trim()
  if (/[\uAC00-\uD7A3]/.test(text)) {
    const letters = [...text.replace(/\s/g, '')]
    return (person && letters.length >= 3 ? letters.slice(1) : letters).slice(0, 2).join('')
  }
  const words = text.split(/\s+/).filter(Boolean)
  return (words.length > 1 ? words[0][0] + words[1][0] : [...text].slice(0, 2).join('')).toUpperCase()
}

const photos = new Map()
function photo(id) {
  if (!photos.has(id)) {
    photos.set(
      id,
      call('avatar', { id }).then(
        (stored) => (stored ? `data:${stored.type};base64,${stored.data}` : null),
        () => null,
      ),
    )
  }
  return photos.get(id)
}

/** A round picture or initials; `id` is the person's id when there is one. */
function avatar(name, { id = null, size = 36, status = null } = {}) {
  const element = h(`span.avatar.s${size}`, { style: `background: ${colourOf(name)}` }, h('span', { textContent: initials(name, Boolean(id)) }))
  if (id) photo(id).then((source) => source && element.replaceChildren(h('img', { src: source, alt: '' })))
  const state = PRESENCE[status]
  if (state) element.append(h(`span.presence.${state}`))
  return element
}

const statusOf = (chat) => (chat.kind === 'oneOnOne' ? presence[chat.members[0]?.id] : null)

// Lists

function conversation(id) {
  const chat = sidebar.chats.find((candidate) => candidate.id === id)
  if (chat) return { ...chat, channel: false }
  for (const team of sidebar.teams) {
    const channel = team.channels.find((candidate) => candidate.id === id)
    if (channel) return { ...channel, title: `${team.name} / ${channel.name}`, teamName: team.name, channel: true }
  }
  return null
}

function when(value) {
  if (!value) return ''
  const date = new Date(value)
  const days = Math.round((startOfDay(new Date()) - startOfDay(date)) / 86400000)
  if (days === 0) return clock.format(date)
  if (days === 1) return t('어제')
  return (date.getFullYear() === new Date().getFullYear() ? shortDate : longDate).format(date)
}

function previewOf(chat) {
  if (!chat.preview) return ''
  const mine = chat.previewSender && chat.previewSender === me?.name
  const sender = mine ? t('나') : chat.kind === 'oneOnOne' ? '' : chat.previewSender
  return sender ? `${sender}: ${chat.preview}` : chat.preview
}

function passesFilters(chat) {
  if (filters.has('unread') && !chat.unread) return false
  const kinds = ['oneOnOne', 'group'].filter((kind) => filters.has(kind))
  return kinds.length === 0 || kinds.includes(chat.kind === 'oneOnOne' ? 'oneOnOne' : 'group')
}

const searching = () => $('#search').value.trim()

function drawList() {
  // In the Teams view the search box narrows the list; in chat it shows message results instead.
  if (view === 'chat' && searching()) return
  $('#list').replaceChildren(...{ activity: activityRows, teams: teamRows, chat: chatRows }[view]?.() ?? [])
}

function toggleSection(key) {
  if (!collapsed.delete(key)) collapsed.add(key)
  localStorage.setItem('teams.collapsed', JSON.stringify([...collapsed]))
  drawList()
}

function sectionHead(key, ...content) {
  return h(
    `button.section${collapsed.has(key) ? '.collapsed' : ''}`,
    { type: 'button', 'aria-expanded': String(!collapsed.has(key)), click: () => toggleSection(key) },
    icon('keyboard_arrow_down'),
    ...content,
  )
}

function chatRows() {
  const shown = sidebar.chats.filter(passesFilters)
  const section = (key, title, chats) =>
    chats.length ? [sectionHead(key, h('span', { textContent: title })), ...(collapsed.has(key) ? [] : chats.map(chatRow))] : []
  const rows = [
    ...section('pinned', t('즐겨찾기'), shown.filter((chat) => chat.pinned)),
    ...section('recent', t('최근'), shown.filter((chat) => !chat.pinned)),
  ]
  return rows.length ? rows : [h('p.quiet.none', { textContent: t('대화가 없습니다.') })]
}

/** A pointer position that `menu` can anchor to. */
const pointAt = ({ clientX: x, clientY: y }) => ({ getBoundingClientRect: () => ({ left: x, top: y, bottom: y }), focus() {} })

function chatRow(chat) {
  const person = chat.kind === 'oneOnOne' ? chat.members[0]?.id : null
  const row = h(
    'button.row',
    { type: 'button', click: attempt(() => openConversation(chat.id)), 'aria-current': String(open === chat.id) },
    avatar(chat.title, { id: person, status: statusOf(chat) }),
    h(
      'span.text',
      {},
      h('span.line', {}, h('span.name', { textContent: chat.title }), h('time', { textContent: when(chat.at) })),
      h('span.line', {}, h('span.preview', { textContent: previewOf(chat) }), chat.muted && icon('notifications_off'), chat.unread && h('span.dot')),
    ),
  )
  const more = iconButton('more_horiz', t('더 보기'), () => chatMenu(chat, more))
  more.classList.add('more')
  return h(
    `div.item${open === chat.id ? '.selected' : ''}${chat.unread ? '.unread' : ''}`,
    { contextmenu: (event) => (event.preventDefault(), chatMenu(chat, pointAt(event))) },
    row,
    more,
  )
}

function chatMenu(chat, anchor) {
  const act = (method, params) => attempt(() => call(method, { conversation: chat.id, ...params }))
  menu(anchor, [
    ['keep', chat.pinned ? t('고정 해제') : t('고정'), act('pinChat', { on: !chat.pinned })],
    [chat.muted ? 'notifications' : 'notifications_off', chat.muted ? t('알림 켜기') : t('알림 끄기'), act('mute', { on: !chat.muted })],
    chat.unread ? ['done_all', t('읽음으로 표시'), act('markRead')] : ['mail', t('읽지 않음으로 표시'), act('markUnread')],
  ])
}

function teamRows() {
  const needle = searching().toLowerCase()
  const matches = (name) => name.toLowerCase().includes(needle)
  // A team found by its own name keeps all its channels.
  const teams = sidebar.teams
    .map((team) => (matches(team.name) ? team : { ...team, channels: team.channels.filter((channel) => matches(channel.name)) }))
    .filter((team) => matches(team.name) || team.channels.length)
  if (teams.length === 0) return [h('p.quiet.none', { textContent: t('팀이 없습니다.') })]
  return teams.flatMap((team) => {
    // Found teams start open, whatever was collapsed before.
    const key = `${needle ? 'found' : 'team'}:${team.id}`
    const unread = team.channels.some((channel) => channel.unread)
    const head = sectionHead(
      key,
      h('span.tile', { style: `background: ${colourOf(team.name)}`, textContent: initials(team.name, false).slice(0, 1) }),
      h(`span.name${unread ? '.unread' : ''}`, { textContent: team.name }),
    )
    return [head, ...(collapsed.has(key) ? [] : team.channels.map(channelRow))]
  })
}

function channelRow(channel) {
  return h(
    `div.item.channel${open === channel.id ? '.selected' : ''}${channel.unread ? '.unread' : ''}`,
    {
      contextmenu: (event) => {
        event.preventDefault()
        if (channel.unread) menu(pointAt(event), [['done_all', t('읽음으로 표시'), attempt(() => call('markRead', { conversation: channel.id }))]])
      },
    },
    h(
      'button.row',
      { type: 'button', click: attempt(() => openConversation(channel.id)), 'aria-current': String(open === channel.id) },
      icon('tag'),
      h('span.name', { textContent: channel.name }),
      channel.unread && h('span.dot'),
    ),
  )
}

// Activity: what Teams tells the user about

const ACTIVITY = {
  mention: ['alternate_email', '멘션'], reaction: ['mood', '받은 반응'], reply: ['reply', '답장'],
  call: ['call_missed', '통화'], meeting: ['calendar_month', '일정'], other: ['notifications', '알림'],
}

function activityRows() {
  if (activity.length === 0) return [h('p.quiet.none', { textContent: t('새 알림이 없습니다.') })]
  return activity.map((item) => {
    const [picture, label] = ACTIVITY[item.kind]
    const place = item.topic || conversation(item.conversation)?.title
    const name = item.name ?? 'Teams'
    return h(
      `div.item.activity${item.read ? '' : '.unread'}`,
      {},
      h(
        'button.row',
        { type: 'button', click: attempt(() => openActivity(item)) },
        avatar(name, { id: item.user }),
        h(
          'span.text',
          {},
          h('span.line', {}, h('span.name', { textContent: name }), h('time', { textContent: when(item.at) })),
          h('span.line.what', {}, icon(picture), h('span.preview', { textContent: place ? `${t(label)} · ${place}` : t(label) }), !item.read && h('span.dot')),
          item.preview && h('span.preview', { textContent: item.preview }),
        ),
      ),
    )
  })
}

async function openActivity(item) {
  const read = item.read ? null : call('readActivity', { id: item.id })
  if (conversation(item.conversation)) {
    await openConversation(item.conversation)
    document.querySelector(`[data-message="${CSS.escape(item.message ?? '')}"]`)?.scrollIntoView({ block: 'center' })
  } else if (item.kind === 'meeting') {
    toParent({ type: 'view', view: 'calendar' })
    await setView('calendar')
  } else if (/^https?:/i.test(item.url ?? '')) toParent({ type: 'openUrl', url: item.url })
  await read
}

async function loadActivity() {
  activity = await call('activity')
  reportUnread()
  if (view === 'activity') drawList()
}

function reportUnread() {
  const news = activity.filter((item) => !item.read).length
  const chats = sidebar.chats.filter((chat) => chat.unread && !chat.muted).length
  const teams = sidebar.teams.flatMap((team) => team.channels).filter((channel) => channel.unread).length
  $('#mark-read').hidden = !{ activity: news, teams, chat: sidebar.chats.some((chat) => chat.unread) }[view]
  const key = `${chats}/${teams}/${news}`
  if (key === reported) return
  reported = key
  toParent({ type: 'unread', chats, teams, activity: news })
}

async function loadSidebar() {
  sidebar = await call('sidebar')
  reportUnread()
  drawList()
  drawHeader()
  await ensureOpen()
}

async function loadPresence() {
  const ids = sidebar.chats
    .filter((chat) => chat.kind === 'oneOnOne')
    .map((chat) => chat.members[0]?.id)
    .filter(Boolean)
    .slice(0, 50)
  if (ids.length) presence = await call('presence', { ids })
  drawList()
  drawHeader()
}

// Search in the list

async function searchMessages() {
  const text = searching()
  if (!text || view !== 'chat') return drawList()
  const hits = await call('search', { query: text })
  $('#list').replaceChildren(
    h('p.quiet.none', { textContent: t('검색 결과 {n}개', { n: hits.length }) }),
    ...hits.map((hit) =>
      h(
        'button.hit',
        { type: 'button', click: attempt(() => go(hit.conversation)) },
        h('span.line', {}, h('span.name', { textContent: `${hit.sender ?? ''} · ${conversation(hit.conversation)?.title ?? ''}` }), h('time', { textContent: when(hit.at) })),
        h('span.preview', { textContent: hit.snippet }),
      ),
    ),
  )
}

$('#mark-read').addEventListener('click', attempt(async () => {
  $('#mark-read').disabled = true
  try {
    if (view === 'activity') await call('readActivity')
    else await call('markAllRead', { channels: view === 'teams' })
  } finally {
    $('#mark-read').disabled = false
  }
}))
$('#search').addEventListener('input', () => drawList())
$('#search').addEventListener('change', attempt(searchMessages))
$('#find').addEventListener('click', () => {
  const on = $('#search-box').hidden
  $('#search-box').hidden = !on
  $('#find').ariaPressed = String(on)
  if (on) $('#search').focus()
  else {
    $('#search').value = ''
    drawList()
  }
})

function showFilters(on) {
  $('#filters').hidden = !on
  $('#filter').ariaPressed = String(on)
  if (!on) filters.clear()
  for (const pill of document.querySelectorAll('[data-filter]')) pill.ariaPressed = String(filters.has(pill.dataset.filter))
  drawList()
}
$('#filter').addEventListener('click', () => showFilters($('#filters').hidden))
for (const pill of document.querySelectorAll('[data-filter]')) {
  pill.addEventListener('click', () => {
    const { filter } = pill.dataset
    if (!filters.delete(filter)) filters.add(filter)
    pill.ariaPressed = String(filters.has(filter))
    drawList()
  })
}

// Opening a conversation

const kindOf = (id) => (conversation(id)?.channel ? 'teams' : 'chat')

/** Keeps a conversation of the current view open. */
async function ensureOpen() {
  if (view === 'calendar') return
  if (view === 'activity') return drawHeader()
  if (open && conversation(open) && kindOf(open) === view) return
  const last = localStorage.getItem('teams.last')
  const first = view === 'teams' ? sidebar.teams.flatMap((team) => team.channels)[0] : sidebar.chats[0]
  const id = last && conversation(last) && kindOf(last) === view ? last : first?.id
  if (id) return openConversation(id)
  open = null
  listing = true
  drawHeader()
}

/** Opens a conversation of either kind, switching the view when needed. */
async function go(id) {
  if (!conversation(id)) return
  if (kindOf(id) !== view) return setView(kindOf(id), id)
  await openConversation(id)
}

async function openConversation(id) {
  if (open) drafts.set(open, input.value)
  open = id
  listing = false
  limit = PAGE
  messages = []
  attachments = []
  mentions = []
  important = false
  localStorage.setItem('teams.last', id)
  hideSuggestions()
  input.value = drafts.get(id) ?? ''
  setContext(null)
  drawAttachments()
  drawList()
  drawHeader()
  await loadMessages(true)
  await call('open', { conversation: id })
}

function drawHeader() {
  const item = open && conversation(open)
  $('#talk').hidden = !item
  $('#empty').hidden = Boolean(item)
  $('#chat').classList.toggle('listing', listing || !item)
  if (!item) return
  const person = item.kind === 'oneOnOne' ? item.members[0]?.id : null
  $('#talk-avatar').replaceChildren(avatar(item.channel ? item.name : item.title, { id: person, size: 32, status: statusOf(item) }))
  $('#talk-title').textContent = item.channel ? item.name : item.title
  $('#talk-count').textContent = item.channel ? item.teamName : item.kind === 'oneOnOne' ? '' : t('{n}명', { n: item.members.length + 1 })
  $('#talk-more').hidden = item.channel
  $('#subject').hidden = !item.channel || Boolean(context)
}

// Messages

async function loadMessages(toEnd = false) {
  const id = open
  const answer = await call('messages', { conversation: id, limit })
  if (id !== open) return
  messages = answer.messages
  const box = $('#messages')
  const atEnd = toEnd || box.scrollHeight - box.scrollTop - box.clientHeight < 80
  const fromEnd = box.scrollHeight - box.scrollTop
  const older = h('button.button.older', { type: 'button', textContent: t('이전 메시지 더 보기'), click: attempt(loadOlder) })
  box.replaceChildren(...(answer.full ? [older] : []), ...drawMessages(ordered(messages)))
  box.scrollTop = atEnd ? box.scrollHeight : box.scrollHeight - fromEnd
}

async function loadOlder() {
  limit += PAGE
  await call('older', { conversation: open })
  await loadMessages()
}

/** In a channel, replies go below their post. */
function ordered(list) {
  if (!conversation(open)?.channel) return list
  const posts = list.filter((message) => !message.root || !list.some((other) => other.id === message.root))
  return posts.flatMap((post) => [post, ...list.filter((message) => message.root === post.id)])
}

function dayLabel(date) {
  const days = Math.round((startOfDay(new Date()) - startOfDay(date)) / 86400000)
  return days === 0 ? t('오늘') : days === 1 ? t('어제') : dayName.format(date)
}

/** Same sender within five minutes, on the same day, shows as one group. */
function joins(before, message) {
  if (!before || before.event || before.deleted || message.deleted) return false
  const [a, b] = [new Date(before.at), new Date(message.at)]
  return (before.senderId ?? before.sender) === (message.senderId ?? message.sender)
    && Boolean(before.mine) === Boolean(message.mine)
    && startOfDay(a).getTime() === startOfDay(b).getTime()
    && b - a < 5 * 60000
}

function drawMessages(list) {
  const channel = conversation(open)?.channel
  const nodes = []
  let before = null
  for (const message of list) {
    const date = new Date(message.at)
    if (!before || startOfDay(new Date(before.at)).getTime() !== startOfDay(date).getTime()) {
      nodes.push(h('div.day', {}, h('span', { textContent: dayLabel(date) })))
    }
    if (message.event) nodes.push(h('p.event', { textContent: `${message.event} · ${clock.format(date)}` }))
    else nodes.push(channel ? drawPost(message) : drawBubble(message, joins(before, message)))
    nodes.at(-1).dataset.message = message.id
    before = message
  }
  return nodes
}

const act = (message, method, params) =>
  attempt(() => call(method, { conversation: open, id: message.id, root: message.root, ...params }))

const personOf = (message) => ({ id: message.senderId, status: presence[message.senderId] })
const flagged = (message) => Boolean(message.importance) && message.importance !== 'normal'

function drawBubble(message, grouped) {
  const bubble = h(`div.bubble${flagged(message) ? '.important' : ''}`, { title: moment.format(new Date(message.at)) })
  if (message.deleted) bubble.append(deletedNote(message))
  else bubble.append(...drawContent(message), marksOf(message))
  return h(
    `div.msg${message.mine ? '.mine' : ''}${grouped ? '.grouped' : ''}`,
    {},
    !message.mine && (grouped ? h('span.avatar.s28.gap') : avatar(message.sender ?? t('알 수 없는 사용자'), { ...personOf(message), size: 28 })),
    h(
      'div.column',
      {},
      !message.mine && !grouped && h('div.meta', {}, h('strong', { textContent: message.sender ?? t('알 수 없는 사용자') }), h('time', { textContent: clock.format(new Date(message.at)) })),
      h('div.wrap', {}, bubble, !message.deleted && drawStrip(message)),
      reactionRow(message),
    ),
  )
}

function drawPost(message) {
  return h(
    `article.msg.post${message.root ? '.reply' : ''}${flagged(message) ? '.important' : ''}`,
    {},
    h(
      'header',
      {},
      avatar(message.sender ?? t('알 수 없는 사용자'), { ...personOf(message), size: 28 }),
      h('strong', { textContent: message.sender ?? t('알 수 없는 사용자') }),
      h('time', { textContent: moment.format(new Date(message.at)) }),
      !message.deleted && marksOf(message),
    ),
    ...(message.deleted ? [deletedNote(message)] : [...drawContent(message), reactionRow(message)]),
    !message.deleted && !message.root && h('button.button.reply-button', { type: 'button', textContent: t('답장'), click: () => setContext({ kind: 'reply', message }) }),
    !message.deleted && drawStrip(message),
  )
}

function deletedNote(message) {
  return h(
    'p.quiet.deleted',
    {},
    t('삭제된 메시지입니다.'),
    message.mine && h('button.link', { type: 'button', textContent: t('되돌리기'), click: act(message, 'undoDelete') }),
  )
}

function marksOf(message) {
  const marks = [
    flagged(message) && ['priority_high', '중요', 'important'],
    message.edited && ['edit', '편집됨'],
    message.pinned && ['keep', '고정됨'],
    message.saved && ['bookmark', '저장됨'],
  ].filter(Boolean)
  return h('span.marks', {}, ...marks.map(([name, label, kind]) => h(`span.mark${kind ? `.${kind}` : ''}`, { title: t(label), 'aria-label': t(label) }, icon(name))))
}

function drawContent(message) {
  return [
    ...message.quotes.map((quote) => h('blockquote', {}, h('strong', { textContent: quote.sender ?? '' }), h('span', { textContent: ` ${quote.text}` }))),
    message.subject && h('h3.subject', { textContent: message.subject }),
    // The service cleaned this HTML; the page's own policy also blocks scripts and remote pictures.
    message.empty
      ? h('p.quiet', { textContent: t('여기서 표시할 수 없는 메시지입니다. Teams에서 확인하세요.') })
      : h('div.body', { innerHTML: message.html }),
    ...message.images.map(drawImage),
    ...message.files.map(drawFile),
  ].filter(Boolean)
}

function reactionRow(message) {
  if (message.deleted || message.reactions.length === 0) return null
  return h(
    'div.reactions',
    {},
    ...message.reactions.map((reaction) =>
      h('button.chip', {
        type: 'button',
        textContent: `${reaction.emoji} ${reaction.count}`,
        'aria-pressed': String(reaction.mine),
        click: act(message, 'react', { emoji: reaction.emoji, on: !reaction.mine }),
      }),
    ),
  )
}

function drawStrip(message) {
  const react = (emoji) => {
    const mine = message.reactions.some((reaction) => reaction.emoji === emoji && reaction.mine)
    return act(message, 'react', { emoji, on: !mine })
  }
  const more = [
    ['ios_share', t('전달'), () => forward(message)],
    ['content_copy', t('복사'), attempt(() => navigator.clipboard.writeText(message.text))],
    [message.saved ? 'bookmark_remove' : 'bookmark', message.saved ? t('저장 해제') : t('저장'), act(message, 'save', { on: !message.saved })],
    [message.pinned ? 'keep_off' : 'keep', message.pinned ? t('고정 해제') : t('고정'), act(message, 'pin', { on: !message.pinned })],
    ...(message.mine ? [['edit', t('편집'), () => setContext({ kind: 'edit', message })], ['delete', t('삭제'), act(message, 'delete')]] : []),
  ]
  return h(
    'div.strip',
    { role: 'toolbar', 'aria-label': t('메시지 도구') },
    ...QUICK.map((emoji) => h('button.emoji', { type: 'button', textContent: emoji, title: t('반응'), 'aria-label': `${t('반응')} ${emoji}`, click: react(emoji) })),
    iconButton('mood', t('반응 더 보기'), (event) =>
      menu(event.currentTarget, MORE_REACTIONS.map(([emoji, name]) => [h('span.emoji', { textContent: emoji }), t(name), react(emoji)])),
    ),
    iconButton('reply', t('답장'), () => setContext({ kind: 'reply', message })),
    iconButton('more_horiz', t('더 보기'), (event) => menu(event.currentTarget, more)),
  )
}

const FILE_TYPES = {
  docx: 'docx', doc: 'docx', xlsx: 'xlsx', xls: 'xlsx', csv: 'xlsx', pptx: 'pptx', ppt: 'pptx', pdf: 'pdf', hwp: 'hwp', hwpx: 'hwp',
  md: 'md', html: 'html', htm: 'html', xmind: 'mindmap', drawio: 'diagram', whiteboard: 'whiteboard',
  png: 'image', jpg: 'image', jpeg: 'image', gif: 'image', webp: 'image',
}
const fileIcon = (name) => `files/file-${FILE_TYPES[name.split('.').pop().toLowerCase()] ?? 'txt'}.svg`

function sizeText(bytes) {
  if (!bytes) return ''
  const number = (value) => new Intl.NumberFormat(locale, { maximumFractionDigits: 1 }).format(value)
  if (bytes < 1024) return `${number(bytes)} B`
  return bytes < 1048576 ? `${number(bytes / 1024)} KB` : `${number(bytes / 1048576)} MB`
}

function drawFile(file) {
  return h(
    'div.file',
    {},
    h('img', { src: fileIcon(file.name), alt: '' }),
    h('span.info', {}, h('span.name', { textContent: file.name }), h('span.quiet', { textContent: sizeText(file.size) })),
    h('button.button', { type: 'button', textContent: inPanel ? t('열기') : t('탭에서 열기'), click: attempt(() => openAttachment(file)) }),
  )
}

function drawImage(image) {
  const picture = h('img.photo', { alt: image.alt ?? t('사진') })
  const missing = () => picture.replaceWith(t('사진을 불러오지 못했습니다.'))
  call('image', { id: image.id, url: image.url }).then((stored) => {
    if (stored) picture.src = `data:${stored.type};base64,${stored.data}`
    else missing()
  }, missing)
  return picture
}

async function openAttachment(file) {
  const answer = await call('download', { url: file.url })
  const bytes = Uint8Array.from(atob(answer.data), (character) => character.charCodeAt(0)).buffer
  toParent({ type: 'openFile', name: answer.name, bytes }, [bytes])
}

function forward(message) {
  const source = open
  const channels = sidebar.teams.flatMap((team) => team.channels.map((channel) => [channel.id, `${team.name} / ${channel.name}`]))
  const targets = [...sidebar.chats.map((chat) => [chat.id, chat.title]), ...channels]
  dialog(
    t('메시지 전달'),
    [
      labelled(t('받는 대화'), h('select.field', { name: 'target' }, ...choices(targets))),
      h('textarea.field', { name: 'text', placeholder: t('덧붙일 말 (선택)'), rows: 3 }),
    ],
    t('전달'),
    (form) => call('forward', { conversation: source, id: message.id, target: form.get('target'), text: form.get('text') }),
  )
}

// Composer

function setContext(next) {
  context = next
  $('#context').hidden = !next
  if (next) {
    const { sender, text } = next.message
    $('#context span').textContent = next.kind === 'edit' ? t('메시지 편집 중') : t('{name}에게 답장: {text}', { name: sender ?? '', text: text.slice(0, 80) })
    if (next.kind === 'edit') input.value = text
    input.focus()
  }
  refreshComposer()
  if (open) drawHeader()
}

/** Grows the box with the text, from one to eight lines. */
function refreshComposer() {
  input.style.height = 'auto'
  input.style.height = `${Math.min(input.scrollHeight, 160)}px`
  $('#send').classList.toggle('ready', input.value.trim() !== '' || attachments.length > 0)
}

function drawAttachments() {
  const chip = (label, name, remove) =>
    h('button.chip.attached', { type: 'button', title: t('빼기'), 'aria-label': `${label} – ${t('빼기')}`, click: remove }, icon(name), h('span', { textContent: label }), icon('close'))
  $('#files').replaceChildren(
    ...attachments.map((file) =>
      chip(file.name, 'attach_file', () => {
        attachments = attachments.filter((other) => other !== file)
        drawAttachments()
      }),
    ),
    ...(important
      ? [chip(t('중요'), 'priority_high', () => {
          important = false
          drawAttachments()
        })]
      : []),
  )
  refreshComposer()
}

/** What the composer holds, or null when there is nothing to send. */
function outgoing() {
  const text = input.value.trim()
  if (!text && attachments.length === 0) return null
  const { channel } = conversation(open)
  const quoted = context?.kind === 'reply' ? context.message : null
  const place = (person) => text.indexOf(`@${person.name}`)
  return {
    conversation: open,
    text,
    // The service matches mentions in the order they appear in the text.
    mentions: mentions.filter((person) => place(person) >= 0).sort((a, b) => place(a) - place(b)),
    files: attachments,
    important,
    subject: channel && !quoted ? $('#subject').value : '',
    root: channel && quoted ? (quoted.root ?? quoted.id) : null,
    replyTo: !channel && quoted ? quoted.id : null,
  }
}

function clearComposer() {
  input.value = ''
  $('#subject').value = ''
  important = false
  attachments = []
  mentions = []
  drafts.delete(open)
  drawAttachments()
  setContext(null)
}

let sending = false
async function submit() {
  const message = outgoing()
  if (!message || sending) return
  sending = true
  try {
    if (context?.kind === 'edit') {
      await call('edit', { conversation: open, id: context.message.id, text: message.text, mentions: message.mentions })
    } else {
      await call('send', message)
    }
    if (message.conversation === open) clearComposer()
    else drafts.delete(message.conversation)
  } finally {
    sending = false
  }
}

$('#composer').addEventListener('submit', attempt(async (event) => {
  event.preventDefault()
  await submit()
}))
$('#context button').addEventListener('click', () => {
  if (context.kind === 'edit') input.value = ''
  setContext(null)
})

const readBase64 = (file) =>
  new Promise((resolve, reject) => {
    const reader = new FileReader()
    reader.onload = () => resolve(reader.result.slice(reader.result.indexOf(',') + 1))
    reader.onerror = () => reject(reader.error)
    reader.readAsDataURL(file)
  })

$('#attach').addEventListener('click', () => $('#picker').click())
$('#picker').addEventListener('change', attempt(async () => {
  for (const file of $('#picker').files) {
    if (file.size === 0) throw new Error(t('{name}: 빈 파일은 보낼 수 없습니다.', { name: file.name }))
    attachments.push({ name: file.name, data: await readBase64(file) })
  }
  $('#picker').value = ''
  drawAttachments()
}))

$('#format').addEventListener('click', () => {
  const on = $('#formats').hidden
  $('#formats').hidden = !on
  $('#format').ariaPressed = String(on)
  input.focus()
})
for (const button of document.querySelectorAll('[data-format]')) {
  button.addEventListener('click', () => {
    const { selectionStart: start, selectionEnd: end } = input
    const mark = button.dataset.format
    input.setRangeText(mark + input.value.slice(start, end) + mark, start, end, 'end')
    if (start === end) input.selectionStart = input.selectionEnd = start + mark.length
    input.focus()
  })
}

/** A grid of emoji above `anchor`; picking one inserts it where the cursor is. */
function emojiPicker(anchor) {
  document.querySelector('.menu')?.remove()
  const close = () => {
    grid.remove()
    window.removeEventListener('pointerdown', outside, true)
  }
  const outside = (event) => grid.contains(event.target) || anchor.contains(event.target) || close()
  const grid = h(
    'div.menu.emoji-grid',
    { role: 'menu', keydown: (event) => event.key === 'Escape' && (close(), anchor.focus()) },
    ...EMOJI.map((emoji) =>
      h('button', {
        type: 'button',
        role: 'menuitem',
        textContent: emoji,
        click: () => {
          input.setRangeText(emoji, input.selectionStart, input.selectionEnd, 'end')
          close()
          input.focus()
          refreshComposer()
        },
      }),
    ),
  )
  document.body.append(grid)
  const at = anchor.getBoundingClientRect()
  grid.style.left = `${Math.max(8, Math.min(at.right - grid.offsetWidth, innerWidth - grid.offsetWidth - 8))}px`
  grid.style.top = `${Math.max(8, at.top - grid.offsetHeight - 4)}px`
  window.addEventListener('pointerdown', outside, true)
  grid.querySelector('button').focus()
}

$('#emoji').addEventListener('click', (event) => emojiPicker(event.currentTarget))
$('#more').addEventListener('click', (event) =>
  menu(event.currentTarget, [
    ['priority_high', important ? t('중요 표시 해제') : t('중요 표시'), () => ((important = !important), drawAttachments())],
    ['schedule_send', t('예약 전송'), scheduleSend],
  ]),
)

function scheduleSend() {
  const message = outgoing()
  if (!message) return
  dialog(t('예약 전송'), [labelled(t('보낼 시각'), h('input.field', { name: 'at', type: 'datetime-local', required: true }))], t('예약'), async (form) => {
    if (message.files.length || message.replyTo) throw new Error(t('파일이나 답장은 예약할 수 없습니다.'))
    const at = new Date(form.get('at'))
    if (at <= new Date()) throw new Error(t('앞으로의 시각을 고르세요.'))
    await call('schedule', { ...message, sendAt: at.toISOString() })
    clearComposer()
  })
}

// Mentions

const typedName = () => /(?:^|\s)@([^\s@]{1,30})$/.exec(input.value.slice(0, input.selectionStart))?.[1]
let suggestions = []

function hideSuggestions() {
  suggestions = []
  $('#people').hidden = true
}

async function suggest() {
  const name = typedName()
  if (!name) return hideSuggestions()
  const people = await call('people', { query: name })
  if (name !== typedName()) return
  suggestions = people.slice(0, 6)
  $('#people').hidden = suggestions.length === 0
  $('#people').replaceChildren(
    ...suggestions.map((person) =>
      h('li', {}, h('button', { type: 'button', click: () => mention(person) }, avatar(person.name, { id: person.id, size: 24 }), h('span', { textContent: person.name }), h('span.quiet', { textContent: person.title ?? '' }))),
    ),
  )
}

function mention(person) {
  const end = input.selectionStart
  input.setRangeText(`@${person.name} `, end - typedName().length - 1, end, 'end')
  mentions.push({ id: person.id, name: person.name })
  hideSuggestions()
  input.focus()
  refreshComposer()
}

let suggestTimer
let typedAt = 0
input.addEventListener('input', () => {
  refreshComposer()
  clearTimeout(suggestTimer)
  suggestTimer = setTimeout(attempt(suggest), 200)
  if (Date.now() - typedAt > 4000 && input.value) {
    typedAt = Date.now()
    // Others only miss a typing hint when this fails.
    call('typing', { conversation: open }).catch(() => {})
  }
})
input.addEventListener('keydown', attempt(async (event) => {
  // While an input method composes a syllable, Enter belongs to it.
  if (event.isComposing) return
  if (suggestions.length && typedName() && (event.key === 'Enter' || event.key === 'Tab')) {
    event.preventDefault()
    mention(suggestions[0])
  } else if (event.key === 'Escape') {
    hideSuggestions()
  } else if (event.key === 'Enter' && !event.shiftKey) {
    event.preventDefault()
    await submit()
  }
}))

// Conversation head

$('#talk-more').addEventListener('click', (event) => open && chatMenu(conversation(open), event.currentTarget))
$('#scheduled').addEventListener('click', attempt(showScheduled))
$('#show-list').addEventListener('click', () => {
  listing = true
  drawHeader()
})
$('#expand').addEventListener('click', () => toParent({ type: 'expandPanel', conversation: open }))
$('#close').addEventListener('click', () => toParent({ type: 'closePanel' }))

async function showScheduled() {
  const list = (await call('scheduled')).filter((entry) => entry.conversation === open)
  const cancel = (id) => attempt(async () => {
    await call('cancelScheduled', { id })
    $('#dialog').close()
  })
  const rows = list.map((entry) =>
    h(
      'div.scheduled',
      {},
      h('div', { innerHTML: entry.html }),
      h('span.quiet', { textContent: moment.format(new Date(entry.sendAt)) }),
      h('button.button', { type: 'button', textContent: t('취소'), click: cancel(entry.id) }),
    ),
  )
  dialog(t('예약한 메시지'), rows.length ? rows : [h('p', { textContent: t('예약한 메시지가 없습니다.') })])
}

$('#new-chat').addEventListener('click', () => {
  const chosen = new Map()
  const picked = h('div.chips')
  const found = h('div.found')
  const choose = (change) => () => {
    change()
    picked.replaceChildren(
      ...[...chosen].map(([id, name]) => h('button.chip', { type: 'button', click: choose(() => chosen.delete(id)) }, h('span', { textContent: name }), icon('close'))),
    )
  }
  const search = attempt(async () => {
    const text = name.value.trim()
    const people = text.length > 1 ? await call('people', { query: text }) : []
    if (text !== name.value.trim()) return
    found.replaceChildren(
      ...people.slice(0, 8).map((person) =>
        h('button.person', { type: 'button', click: choose(() => chosen.set(person.id, person.name)) }, avatar(person.name, { id: person.id, size: 28 }), h('span', { textContent: person.name }), h('span.quiet', { textContent: person.mail ?? '' })),
      ),
    )
  })
  const name = h('input.field', { type: 'search', placeholder: t('이름으로 찾기 (두 글자 이상)'), input: search })
  dialog(t('새 채팅'), [picked, name, found, h('input.field', { name: 'topic', placeholder: t('그룹 이름 (선택)') })], t('시작'), async (form) => {
    if (chosen.size === 0) throw new Error(t('한 명 이상 고르세요.'))
    const id = await call('createChat', { ids: [...chosen.keys()], topic: form.get('topic') })
    await loadSidebar()
    await openConversation(id)
  })
})

// Calendar

const HOUR = 48
const RESPONSES = { Organizer: '주최자', Accepted: '수락함', Tentative: '미정', Declined: '거절함', NotResponded: '응답 안 함' }
const response = (name) => t(RESPONSES[name] ?? RESPONSES.NotResponded)
const storedMode = localStorage.getItem('teams.calendar')
let mode = ['day', 'workweek', 'week'].includes(storedMode) ? storedMode : 'week'
let anchor = startOfDay(new Date())
let days = []
let events = []
let scrolled = false

const startOfWeek = (date) => addDays(startOfDay(date), -((date.getDay() + 6) % 7))
const shownMode = () => (isNarrow() ? 'day' : mode)

function visibleDays() {
  if (shownMode() === 'day') return [anchor]
  return Array.from({ length: mode === 'week' ? 7 : 5 }, (_, offset) => addDays(startOfWeek(anchor), offset))
}

async function loadCalendar() {
  days = visibleDays()
  const [first, last] = [days[0], days.at(-1)]
  $('#range').textContent = days.length === 1 ? dayName.format(first) : `${monthDay.format(first)} – ${monthDay.format(last)}`
  for (const button of document.querySelectorAll('[data-mode]')) button.ariaPressed = String(button.dataset.mode === shownMode())
  events = await call('calendar', { start: first.toISOString(), end: addDays(last, 1).toISOString() })
  events.sort((a, b) => a.start.localeCompare(b.start))
  drawCalendar()
}

const overlaps = (event, from, to) => new Date(event.start) < to && new Date(event.end) > from

/** Lays out events that overlap in time side by side. Returns `[event, column, columns]`. */
function layout(list) {
  const placed = []
  let group = []
  let groupEnd = 0
  const finish = () => {
    const columns = Math.max(0, ...group.map((entry) => entry[1] + 1))
    for (const [event, column] of group) placed.push([event, column, columns])
    group = []
  }
  for (const event of list) {
    if (group.length && event.from >= groupEnd) finish()
    const taken = new Set(group.filter(([other]) => other.to > event.from).map((entry) => entry[1]))
    let column = 0
    while (taken.has(column)) column++
    group.push([event, column])
    groupEnd = Math.max(groupEnd, event.to)
  }
  finish()
  return placed
}

function drawCalendar() {
  const scroll = $('#cal-scroll')
  const top = scroll.scrollTop
  const style = `--days: ${days.length}`
  const today = startOfDay(new Date()).getTime()
  const heads = days.map((day) =>
    h(`div.day-head${day.getTime() === today ? '.today' : ''}`, {}, h('span', { textContent: weekday.format(day) }), h('strong', { textContent: String(day.getDate()) })),
  )
  const allDay = days.map((day) =>
    h('div.all-day-cell', {}, ...events.filter((event) => event.allDay && overlaps(event, day, addDays(day, 1))).map(drawChip)),
  )
  const head = h('div.cal-head', { style }, h('div.corner'), ...heads, h('div.corner.all-day-label', { textContent: t('종일') }), ...allDay)
  const hours = Array.from({ length: 24 }, (_, hour) => h('span', { textContent: hour ? hourName.format(new Date(2000, 0, 1, hour)) : '' }))
  const columns = days.map((day) => dayColumn(day, day.getTime() === today))
  scroll.replaceChildren(head, h('div.cal-body', { style }, h('div.axis', {}, ...hours), ...columns))
  scroll.scrollTop = scrolled ? top : 8 * HOUR - 12
  scrolled = true
}

function dayColumn(day, isToday) {
  const next = addDays(day, 1)
  const clipped = events
    .filter((event) => !event.allDay && overlaps(event, day, next))
    .map((event) => ({ source: event, from: (Math.max(new Date(event.start), day) - day) / 60000, to: (Math.min(new Date(event.end), next) - day) / 60000 }))
  const column = h(
    'div.day-column',
    { click: (event) => !event.target.closest('.event') && newEventAt(day, event.offsetY) },
    ...Array.from({ length: 24 }, () => h('div.slot')),
    ...layout(clipped).map(([clip, index, count]) => drawEvent(clip, index, count)),
  )
  if (isToday) column.append(h('div.now', { style: `top: ${nowOffset()}px` }))
  return column
}

const nowOffset = () => ((Date.now() - startOfDay(new Date())) / 3600000) * HOUR

setInterval(() => {
  const line = $('.now')
  if (line) line.style.top = `${nowOffset()}px`
}, 60000)

const eventClass = (event) => `${event.response}${event.cancelled ? '.cancelled' : ''}`
const eventTitle = (event) => event.subject || t('(제목 없음)')

function drawChip(event) {
  return h(`button.event.chip.${eventClass(event)}`, { type: 'button', textContent: eventTitle(event), title: eventTitle(event), click: () => showEvent(event) })
}

function drawEvent({ source: event, from, to }, index, count) {
  const height = Math.max(((to - from) * HOUR) / 60, 20)
  const element = h(`button.event.block.${eventClass(event)}`, { type: 'button', title: eventTitle(event), click: () => showEvent(event) })
  element.setAttribute('style', `top: ${(from * HOUR) / 60}px; height: ${height - 2}px; left: calc(${(index / count) * 100}% + 2px); width: calc(${100 / count}% - 4px)`)
  element.append(h('strong', { textContent: eventTitle(event) }))
  if (height >= 40) element.append(h('span', { textContent: `${clock.format(new Date(event.start))} – ${clock.format(new Date(event.end))}` }))
  if (height >= 58 && event.location) element.append(h('span', { textContent: event.location }))
  return element
}

function showEvent(event) {
  const run = (method, params) =>
    attempt(async () => {
      await call(method, { id: event.id, uid: event.uid, ...params })
      $('#dialog').close()
    })
  const button = (textContent, click, name) => h('button.button', { type: 'button', click }, name && icon(name), textContent)
  const about = [event.organizer && t('주최자: {name}', { name: event.organizer }), event.location, t('내 응답: {state}', { state: response(event.response) })]
  const attendees = event.attendees.map((person) => `${person.name} (${response(person.response)})`).join(', ')
  const replies = [['accept', '수락'], ['tentative', '미정'], ['decline', '거절']]
  dialog(eventTitle(event), [
    h('p', { textContent: `${moment.format(new Date(event.start))} – ${moment.format(new Date(event.end))}` }),
    h('p.quiet', { textContent: about.filter(Boolean).join(' · ') }),
    attendees ? h('p', { textContent: t('참석자: {names}', { names: attendees }) }) : '',
    event.html ? h('div.details', { innerHTML: event.html }) : '',
    h(
      'div.actions.start',
      {},
      event.joinUrl && button(t('Teams에서 참가'), () => toParent({ type: 'openUrl', url: event.joinUrl }), 'open_in_new'),
      ...(event.response === 'Organizer'
        ? [button(t('일정 삭제'), run('deleteEvent'), 'delete')]
        : replies.map(([reply, label]) => button(t(label), run('respond', { reply })))),
    ),
  ])
}

const localInput = (date) => new Date(date.getTime() - date.getTimezoneOffset() * 60000).toISOString().slice(0, 16)

function newEvent(subject = '', start = null) {
  if (!start) {
    start = new Date()
    start.setHours(start.getHours() + 1, 0, 0, 0)
  }
  const time = (label, name, value) => labelled(label, h('input.field', { name, type: 'datetime-local', required: true, value }))
  dialog(
    t('새 일정'),
    [
      h('input.field', { name: 'subject', placeholder: t('제목'), required: true, value: subject, 'aria-label': t('제목') }),
      time(t('시작'), 'start', localInput(start)),
      time(t('끝'), 'end', localInput(new Date(start.getTime() + 3600000))),
      h('input.field', { name: 'attendees', placeholder: t('참석자 메일 (쉼표로 구분)') }),
      labelled(t('반복'), h('select.field', { name: 'repeat' }, ...choices([['never', t('없음')], ['daily', t('매일')], ['weekdays', t('평일')], ['weekly', t('매주')]]))),
      h('textarea.field', { name: 'details', placeholder: t('내용'), rows: 3 }),
      h('p.quiet', { textContent: t('Teams 모임으로 만들고 참석자에게 초대를 보냅니다.') }),
    ],
    t('만들기'),
    async (form) => {
      const [from, to] = [new Date(form.get('start')), new Date(form.get('end'))]
      if (to <= from) throw new Error(t('끝 시각은 시작 시각보다 늦어야 합니다.'))
      await call('createEvent', {
        subject: form.get('subject'),
        start: from.toISOString(),
        end: to.toISOString(),
        attendees: form.get('attendees').split(/[,;]/).map((address) => address.trim()).filter(Boolean),
        repeat: form.get('repeat'),
        details: form.get('details'),
      })
      await loadCalendar()
    },
  )
}

function newEventAt(day, offset) {
  const start = new Date(day)
  start.setMinutes(Math.floor((offset / HOUR) * 2) * 30)
  newEvent('', start)
}

$('#new-event').addEventListener('click', () => newEvent())
const step = (direction) => attempt(async () => {
  anchor = addDays(anchor, direction * (shownMode() === 'day' ? 1 : 7))
  await loadCalendar()
})
$('#previous').addEventListener('click', step(-1))
$('#next').addEventListener('click', step(1))
$('#today').addEventListener('click', attempt(async () => {
  anchor = startOfDay(new Date())
  await loadCalendar()
}))
for (const button of document.querySelectorAll('[data-mode]')) {
  button.addEventListener('click', attempt(async () => {
    mode = button.dataset.mode
    localStorage.setItem('teams.calendar', mode)
    await loadCalendar()
  }))
}

// Views and connection

function drawView() {
  $('#chat').hidden = view === 'calendar'
  $('#calendar').hidden = view !== 'calendar'
  $('#title').textContent = { activity: t('알림'), teams: t('팀') }[view] ?? t('채팅')
  $('#find').hidden = view === 'activity'
  if (view === 'activity') $('#search-box').hidden = true
  const searchName = view === 'teams' ? t('팀 검색') : t('메시지 검색')
  $('#search').placeholder = $('#search').ariaLabel = $('#find').title = $('#find').ariaLabel = searchName
  $('#filter').hidden = $('#new-chat').hidden = view !== 'chat'
  reportUnread()
  $('#filters').hidden = view !== 'chat' || $('#filter').ariaPressed !== 'true'
}

async function setView(next, id = null) {
  $('#dialog').close()
  // The search box means something else in each view.
  if (next !== view) $('#search').value = ''
  view = next
  drawView()
  if (view === 'calendar') return loadCalendar()
  // The list comes first: opening a conversation is up to the user.
  if (view === 'activity') listing = true
  drawList()
  if (id && conversation(id)) await openConversation(id)
  else await ensureOpen()
}

function fitWidth() {
  const narrow = isNarrow()
  const changed = document.body.classList.contains('narrow') !== narrow
  document.body.classList.toggle('narrow', narrow)
  if (changed && view === 'calendar') loadCalendar().catch(() => {})
}
window.addEventListener('resize', fitWidth)

// Organizations. Choosing another one restarts the Teams service, so the page starts over too.

let orgs = []

async function loadOrgs() {
  orgs = await call('orgs')
  $('#org').hidden = orgs.length < 2
  $('#org').textContent = orgs.find((org) => org.active)?.name ?? t('조직 전환')
}

$('#org').addEventListener('click', () =>
  menu(
    $('#org'),
    orgs.map((org) => [org.active ? 'check' : 'domain', org.name, attempt(() => !org.active && call('switchOrg', { id: org.id }))]),
  ),
)

function restart() {
  // Time for the old service to end, so the next request starts a new one.
  setTimeout(() => {
    const address = new URL(location.href)
    address.searchParams.set('view', view)
    location.replace(address)
  }, 1000)
}

const CONNECTIONS = {
  connecting: 'Teams에 연결하는 중… 처음에는 몇 분 걸릴 수 있습니다',
  signIn: '로그인이 필요합니다',
  offline: '오프라인: 저장된 내용만 보입니다',
}

async function connected(name) {
  $('#connection').hidden = name === 'connected'
  $('#connection span').textContent = t(CONNECTIONS[name] ?? name)
  $('#login').hidden = name !== 'signIn'
  const state = await call('state')
  me = state.me
  $('#demo').hidden = !state.demo
  await loadOrgs()
  await loadSidebar()
  await loadActivity()
  if (name !== 'connected') return
  if (view === 'calendar') await loadCalendar()
  await loadPresence()
}
$('#login').addEventListener('click', attempt(() => call('login')))

/** Runs once for a burst of events. */
function settled(work) {
  let timer
  return () => {
    clearTimeout(timer)
    timer = setTimeout(attempt(work), 150)
  }
}
const refreshMessages = settled(() => open && loadMessages())
let typingTimer

const EVENTS = {
  connection: attempt(connected),
  orgs: attempt(loadOrgs),
  orgSwitched: restart,
  sidebar: settled(loadSidebar),
  activity: settled(loadActivity),
  messages: (id) => id === open && refreshMessages(),
  presence: settled(loadPresence),
  calendar: settled(() => view === 'calendar' && loadCalendar()),
  typing({ conversation: id, name }) {
    if (id !== open) return
    $('#typing').textContent = t('{name} 님이 입력하는 중…', { name })
    clearTimeout(typingTimer)
    typingTimer = setTimeout(() => ($('#typing').textContent = ''), 6000)
  },
}

/** Answers the shell's search box: chats and channels by title, messages through the service. */
async function answerQuery({ id, text }) {
  const needle = text.trim().toLowerCase()
  const titles = [
    ...sidebar.chats.map((chat) => ({ kind: 'chat', id: chat.id, title: chat.title, detail: previewOf(chat), at: chat.at })),
    ...sidebar.teams.flatMap((team) =>
      team.channels.map((channel) => ({ kind: 'channel', id: channel.id, title: `${team.name} / ${channel.name}`, detail: team.name })),
    ),
  ]
  const results = needle ? titles.filter((entry) => entry.title.toLowerCase().includes(needle)).slice(0, 5) : []
  if (needle.length >= 2) {
    const hits = await call('search', { query: text.trim() })
    results.push(
      ...hits.slice(0, 5).map((hit) => ({ kind: 'message', id: hit.conversation, title: conversation(hit.conversation)?.title ?? hit.sender ?? '', detail: hit.snippet, at: hit.at })),
    )
  }
  toParent({ type: 'answer', id, results })
}

window.addEventListener('message', async (event) => {
  if (event.source !== window.parent) return
  const { data } = event
  if (data?.type === 'teams') {
    if (event.origin !== parentOrigin) return
    const { message } = data
    if (message.event) return void EVENTS[message.event]?.(message.data)
    const request = waiting.get(message.id)
    if (!request) return
    waiting.delete(message.id)
    if (message.error) request.reject(new Error(message.error))
    else request.resolve(message.result)
    return
  }
  if (!['show', 'query', 'newEvent'].includes(data?.type)) return
  await greeted
  if (event.origin !== parentOrigin) return
  if (data.type === 'show') await attempt(() => setView(data.view ?? view, data.conversation))()
  if (data.type === 'query') await attempt(() => answerQuery(data))()
  if (data.type === 'newEvent') {
    await attempt(() => setView('calendar'))()
    newEvent(data.subject ?? '')
  }
})

document.addEventListener('click', (event) => {
  const link = event.target.closest?.('a[href]')
  if (!link) return
  event.preventDefault()
  toParent({ type: 'openUrl', url: link.href })
})

document.addEventListener('keydown', (event) => {
  if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'k') {
    event.preventDefault()
    toParent({ type: 'palette' })
  }
})

drawIcons()
translatePage(t)
$('#expand').hidden = $('#close').hidden = !inPanel
fitWidth()
drawView()
attempt(async () => {
  window.parent.postMessage({ type: 'loaded' }, '*')
  await greeted
  await connected((await call('state')).connection)
})()
passKeys(window, toParent)
