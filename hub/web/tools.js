/**
 * The tools around our own editors: one bar at the top, and tools beside what is selected.
 * `send(id, value, bytes)` asks the document for something; `update(state)` shows its answer.
 */
import { locale, translator } from './i18n.js'
import tables from './tools.strings.js'
import { h, icon, menu } from './ui.js'

const t = translator(tables)
const number = new Intl.NumberFormat(locale)
const COLORS = ['#FFFFFF', '#FDE68A', '#FED7AA', '#FBCFE8', '#DDD6FE', '#BFDBFE', '#BBF7D0', '#EF4444', '#F97316', '#16A34A', '#2563EB', '#9333EA', '#6B7280', '#1F2937']
const SHAPES = [
  ['rectangle', '사각형'],
  ['rounded', '둥근 사각형'],
  ['ellipse', '타원'],
  ['triangle', '삼각형'],
  ['diamond', '마름모'],
  ['star', '별'],
  ['bubble', '말풍선'],
  ['arrow', '화살표'],
]

/** The keyboard stays with the document when a tool is pressed. */
const keepFocus = (event) => event.preventDefault()

function tool(picture, label, click, attributes = {}) {
  return h('button.icon-button', { type: 'button', title: label, 'aria-label': label, pointerdown: keepFocus, mousedown: keepFocus, click, ...attributes }, typeof picture === 'string' ? icon(picture) : picture)
}
const letter = (text, style = '') => h(`span.letter${style}`, { textContent: text })
const flipped = (name) => {
  const picture = icon(name)
  picture.classList.add('flip')
  return picture
}
const separator = () => h('span.sep')
const word = (label, click, ...after) => h('button.word', { type: 'button', pointerdown: keepFocus, mousedown: keepFocus, click }, label, ...after)

/** A small box below `anchor`, closed by a press outside or Escape. */
function popup(anchor, content) {
  menu(anchor, [])
  const box = document.querySelector('.menu')
  box.append(content)
  const at = anchor.getBoundingClientRect()
  box.style.top = `${Math.max(8, Math.min(at.bottom + 4, innerHeight - box.offsetHeight - 8))}px`
  box.style.left = `${Math.max(8, Math.min(at.left, innerWidth - box.offsetWidth - 8))}px`
  return () => {
    box.remove()
    window.dispatchEvent(new Event('blur'))
  }
}

function askText(anchor, { value = '', placeholder, lines = 1, done }) {
  const field = h(lines > 1 ? 'textarea.field' : 'input.field', { value, placeholder, 'aria-label': placeholder, ...(lines > 1 ? { rows: lines } : {}) })
  const finish = () => {
    close()
    done(field.value.trim())
  }
  field.addEventListener('keydown', (event) => {
    if (event.isComposing || event.key !== 'Enter' || (lines > 1 && !event.ctrlKey)) return
    event.preventDefault()
    finish()
  })
  const close = popup(anchor, h('div.prompt', {}, field, h('button.button.primary', { type: 'button', textContent: t('확인'), click: finish })))
  field.focus()
  field.select()
}

function askColor(anchor, current, choose, clear) {
  const pick = (value) => () => {
    close()
    choose(value)
  }
  const own = h('input', { type: 'color', value: /^#[0-9a-f]{6}$/i.test(current) ? current : '#4f52b2', title: t('다른 색'), 'aria-label': t('다른 색'), change: (event) => pick(event.target.value.toUpperCase())() })
  const close = popup(
    anchor,
    h(
      'div.colors',
      {},
      ...COLORS.map((color) =>
        h('button', { type: 'button', title: color, 'aria-label': color, 'aria-pressed': String(color === current), click: pick(color) }, h('span.swatch', { style: `background: ${color}` })),
      ),
      own,
      clear && h('button', { type: 'button', title: t('원래 색'), 'aria-label': t('원래 색'), click: pick('') }, icon('format_clear')),
    ),
  )
}

export function addTools({ kind, bar, stage, box, facts, send, focus }) {
  let state = {}
  const run = (id, value) => () => {
    send(id, value)
    focus()
  }
  const redraws = []
  /** Adds an element and keeps it up to date with the document. */
  const live = (element, update) => {
    redraws.push(() => update(element, state))
    return element
  }
  const history = [tool('undo', `${t('실행 취소')} (Ctrl+Z)`, run('undo')), tool(flipped('undo'), `${t('다시 실행')} (Ctrl+Y)`, run('redo')), separator()]

  const zoom = () =>
    h(
      'div.float.zoom',
      {},
      tool('zoom_out', t('축소'), run('zoom', 1 / 1.2)),
      live(h('span.quiet'), (element, { zoom: value = 1 }) => (element.textContent = `${Math.round(value * 100)}%`)),
      tool('zoom_in', t('확대'), run('zoom', 1.2)),
      tool('crop_free', t('화면에 맞추기'), run('fit')),
    )

  const pages = () => [
    tool('chevron_left', t('이전 쪽'), () => run('page', state.page - 1)(), {}),
    live(h('span.quiet'), (element, { page = 0, pages: list = [''] }) => {
      element.textContent = `${list[page] || t('{n}쪽', { n: page + 1 })} (${page + 1}/${list.length})`
      element.previousSibling.disabled = page === 0
      element.nextSibling.disabled = page >= list.length - 1
    }),
    tool('chevron_right', t('다음 쪽'), () => run('page', state.page + 1)()),
    tool('add', t('쪽 추가'), run('add-page')),
  ]

  /** Tools beside the selection, `above` or below it. */
  function floating(above, ...tools) {
    const element = h('div.float', { hidden: true }, ...tools)
    box.append(element)
    redraws.push(() => {
      element.hidden = !state.anchor
      if (!state.anchor) return
      const [left, top, width, height] = state.anchor
      const gap = 10
      const over = top - element.offsetHeight - gap
      const under = top + height + gap
      const fits = above ? over >= 4 : under + element.offsetHeight > box.clientHeight - 4 && over >= 4
      element.style.top = `${Math.max(4, Math.min(fits ? over : under, box.clientHeight - element.offsetHeight - 4))}px`
      element.style.left = `${Math.max(4, Math.min(left + width / 2 - element.offsetWidth / 2, box.clientWidth - element.offsetWidth - 4))}px`
    })
  }

  // Markdown and HTML

  const askLink = (name, placeholder) => (event) => askText(event.currentTarget, { value: 'https://', placeholder, done: (value) => value && run(name, value)() })
  const link = () => tool('link', t('링크'), askLink('link', t('링크 주소')))

  function modes(first) {
    const key = `mode-${kind.id}`
    const buttons = h('div.segments', { role: 'group' })
    const set = (mode) => {
      localStorage.setItem(key, mode)
      stage.classList.remove('edit', 'split', 'preview')
      stage.classList.add(mode)
      buttons.replaceChildren(
        ...[['edit', first], ['split', '나란히'], ['preview', '미리보기']].map(([id, label]) =>
          h('button', { type: 'button', textContent: t(label), 'aria-pressed': String(id === mode), click: () => set(id) }),
        ),
      )
      focus()
    }
    set(localStorage.getItem(key) ?? (kind.id === 'html' ? 'split' : 'edit'))
    return buttons
  }

  function finder() {
    document.getElementById('finder')?.remove()
    const query = h('input.field', { value: state.text ?? '', placeholder: t('찾기'), 'aria-label': t('찾기') })
    const other = h('input.field', { placeholder: t('바꿀 말'), 'aria-label': t('바꿀 말') })
    const close = () => {
      panel.remove()
      focus()
    }
    const find = (back) => {
      send(back ? 'find-back' : 'find', query.value)
      // Finding moves the keyboard to the document; typing goes on here.
      setTimeout(() => query.focus(), 60)
    }
    const swap = (id) => () => send(id, { find: query.value, with: other.value })
    const panel = h(
      'div#finder',
      {
        keydown: (event) => {
          if (event.isComposing) return
          if (event.key === 'Escape') close()
          if (event.key === 'Enter' && event.target === query) find(event.shiftKey)
        },
      },
      query,
      tool('arrow_upward', t('이전'), () => find(true)),
      tool('arrow_downward', t('다음'), () => find(false)),
      tool('close', t('닫기'), close),
      other,
      h('button.button', { type: 'button', textContent: t('바꾸기'), click: swap('replace') }),
      h('button.button.wide', { type: 'button', textContent: t('모두 바꾸기'), click: swap('replace-all') }),
    )
    panel.id = 'finder'
    stage.append(panel)
    query.focus()
    query.select()
  }

  function textTools() {
    const markdown = kind.id === 'md'
    const headings = [t('본문'), t('제목 1'), t('제목 2'), t('제목 3')]
    const heading = live(
      word('', (event) => menu(event.currentTarget, headings.map((label, level) => [level ? 'format_h1' : 'format_size', label, run('heading', level)])), icon('keyboard_arrow_down')),
      (element, { heading: level = 0 }) => (element.firstChild.data = headings[level]),
    )
    heading.prepend(' ')
    bar.append(
      ...history,
      ...(markdown
        ? [
            heading,
            separator(),
            tool('format_list_bulleted', t('글머리 목록'), run('list')),
            tool('format_list_numbered', t('번호 목록'), run('ordered')),
            tool('check_circle', t('할 일 목록'), run('task')),
            tool('format_quote', t('인용'), run('quote')),
            tool('code_blocks', t('코드 상자'), run('codeblock')),
            tool('table', t('표'), run('table')),
          ]
        : [tool(letter('B'), t('굵게'), run('bold')), tool(letter('I', '.italic'), t('기울임'), run('italic')), tool('code', t('코드'), run('code'))]),
      tool('image', t('그림'), askLink('image', t('그림 주소'))),
      link(),
      h('span.grow'),
      modes(markdown ? '편집' : '소스'),
      tool('search', `${t('찾기와 바꾸기')} (Ctrl+F)`, finder),
    )
    if (markdown) {
      floating(
        true,
        tool(letter('B'), `${t('굵게')} (Ctrl+B)`, run('bold')),
        tool(letter('I', '.italic'), `${t('기울임')} (Ctrl+I)`, run('italic')),
        tool(letter('S', '.strike'), t('취소선'), run('strike')),
        tool('code', t('코드'), run('code')),
        link(),
      )
    }
    facts.hidden = false
    facts.append(
      live(h('span'), (element, { letters = 0, picked = 0 }) => {
        element.textContent = picked ? t('{n}자 선택', { n: number.format(picked) }) : t('{n}자', { n: number.format(letters) })
      }),
      live(h('span'), (element, { lines = 0 }) => (element.textContent = t('{n}줄', { n: number.format(lines) }))),
      h('span', { style: 'flex: 1' }),
      tool('zoom_out', t('축소'), run('zoom', 1 / 1.1), { style: 'height: 22px' }),
      live(h('span'), (element, { zoom: value = 1 }) => (element.textContent = `${Math.round(value * 100)}%`)),
      tool('zoom_in', t('확대'), run('zoom', 1.1), { style: 'height: 22px' }),
    )
    window.addEventListener(
      'keydown',
      (event) => {
        if (!event.ctrlKey || event.shiftKey || event.altKey || event.target.closest?.('#finder, .menu')) return
        const action = { b: run('bold'), i: run('italic'), f: finder }[event.key.toLowerCase()]
        if (!action) return
        event.preventDefault()
        event.stopPropagation()
        action()
      },
      true,
    )
  }

  // Mind map

  function mapTools() {
    const sides = live(
      word('', (event) =>
        menu(event.currentTarget, [
          ['unfold_more', t('양쪽으로 펼치기'), run('both', true)],
          ['arrow_forward', t('오른쪽으로 펼치기'), run('both', false)],
        ]), icon('keyboard_arrow_down')),
      (element, { both }) => (element.firstChild.data = both ? t('양쪽') : t('오른쪽')),
    )
    sides.prepend(' ')
    bar.append(
      ...history,
      word(icon('add'), run('child'), t('하위 주제'), h('kbd', { textContent: 'Tab' })),
      word(t('같은 단계'), run('sibling'), h('kbd', { textContent: 'Enter' })),
      separator(),
      sides,
      h('span.grow'),
      ...pages(),
    )
    const note = live(tool('edit_note', t('메모'), (event) => askText(event.currentTarget, { value: state.note, placeholder: t('이 주제의 메모'), lines: 5, done: (value) => run('note', value)() })), (element, { note: text }) =>
      element.classList.toggle('on', Boolean(text)),
    )
    const address = live(tool('link', t('링크'), (event) => askText(event.currentTarget, { value: state.link || 'https://', placeholder: t('링크 주소'), done: (value) => run('link', value === 'https://' ? '' : value)() })), (element, { link: text }) =>
      element.classList.toggle('on', Boolean(text)),
    )
    const notRoot = (element) => live(element, (target, { root }) => (target.hidden = Boolean(root)))
    floating(
      false,
      tool('add', `${t('하위 주제')} (Tab)`, run('child')),
      notRoot(tool('keyboard_return', `${t('같은 단계')} (Enter)`, run('sibling'))),
      tool('edit', `${t('이름 바꾸기')} (F2)`, run('rename')),
      tool('palette', t('색'), (event) => askColor(event.currentTarget, state.color, (color) => run('color', color)(), true)),
      address,
      note,
      live(tool('unfold_less', `${t('접기와 펴기')} (Space)`, run('fold')), (element, { parent, root }) => (element.hidden = root || !parent)),
      notRoot(separator()),
      notRoot(tool('delete', `${t('삭제')} (Delete)`, run('delete'))),
    )
    box.append(zoom())
  }

  // Whiteboard

  function boardTools() {
    const pick = (id, picture, label) => live(tool(picture, label, run('tool', id)), (element, { tool: current }) => element.classList.toggle('on', current === id))
    const shape = live(
      tool('tool-shape', t('도형'), (event) => menu(event.currentTarget, SHAPES.map(([id, label]) => [`shape-${id}`, t(label), run('tool', id)]))),
      (element, { tool: current }) => element.classList.toggle('on', SHAPES.some(([id]) => id === current)),
    )
    const swatch = () =>
      live(tool(h('span.swatch'), t('색'), (event) => askColor(event.currentTarget, state.color, (color) => run('color', color)())), (element, { color = '#FDE68A' }) => (element.firstChild.style.background = color))
    const picker = h('input', { type: 'file', accept: 'image/png,image/jpeg,image/gif,image/webp', hidden: true })
    picker.addEventListener('change', async () => {
      if (picker.files[0]) send('image', null, await picker.files[0].arrayBuffer())
      picker.value = ''
      focus()
    })
    bar.append(...history, live(h('span.error'), (element, { error }) => (element.textContent = error ?? '')), h('span.grow'), ...pages())
    box.append(
      h(
        'div.float.tall',
        { role: 'toolbar', 'aria-label': t('그리기 도구') },
        pick('select', 'tool-select', `${t('선택')} (Esc)`),
        separator(),
        pick('sticky', 'tool-note', t('메모지')),
        pick('text', 'text_format', t('글')),
        shape,
        pick('connector', 'tool-line', t('연결선')),
        pick('table', 'table', t('표')),
        tool('image', t('그림'), () => picker.click()),
        separator(),
        pick('pen', 'tool-pen', t('펜')),
        pick('highlighter', 'format_ink_highlighter', t('형광펜')),
        pick('eraser', 'tool-eraser', t('지우개')),
        separator(),
        swatch(),
      ),
      zoom(),
      picker,
    )
    floating(
      true,
      swatch(),
      tool('content_copy', `${t('복제')} (Ctrl+D)`, run('duplicate')),
      tool('arrow_upward', t('맨 앞으로'), run('front')),
      tool('arrow_downward', t('맨 뒤로'), run('back')),
      separator(),
      tool('delete', `${t('삭제')} (Delete)`, run('delete')),
    )
  }

  bar.hidden = false
  ;({ md: textTools, html: textTools, mindmap: mapTools, whiteboard: boardTools })[kind.id]()
  const update = (next = state) => {
    state = next
    for (const redraw of redraws) redraw()
  }
  new ResizeObserver(() => update()).observe(box)
  update()
  return update
}
