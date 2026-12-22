/**
 * Fonts installed on this computer, for the Craft apps: a web page cannot see them by itself.
 * The host serves `system-fonts` (`{ "Yu Gothic Bold": "YuGothB.ttc", ... }`) and each file under it.
 * Only what the document names is read, and a face for each script it could need.
 */
import { language } from './i18n.js'

const MAX_BYTES = 240 << 20
const MAX_XML = 48 << 20

/** Names that documents use in their own language, and the names Windows lists. */
const ALIASES = {
  游ゴシック: 'Yu Gothic', 游明朝: 'Yu Mincho', メイリオ: 'Meiryo', 'MS ゴシック': 'MS Gothic', 'MS Pゴシック': 'MS PGothic', 'MS 明朝': 'MS Mincho', 'MS P明朝': 'MS PMincho',
  '맑은 고딕': 'Malgun Gothic', 굴림: 'Gulim', 돋움: 'Dotum', 바탕: 'Batang', 궁서: 'Gungsuh',
  微软雅黑: 'Microsoft YaHei', 宋体: 'SimSun', 黑体: 'SimHei', 等线: 'DengXian', 微軟正黑體: 'Microsoft JhengHei', 新細明體: 'PMingLiU',
}
const STYLES = ['', ' Regular', ' Bold', ' Italic', ' Bold Italic']
const SCRIPTS = { Jpan: /[\u3040-\u30ff]/, Hang: /[\uac00-\ud7a3]/, Hans: /[\u4e00-\u9fff]/ }
/** The first installed one is used. Yu Gothic sits too low beside the Latin letters of the menus. */
const FALLBACK = { Jpan: ['Meiryo', 'Yu Gothic'], Hang: ['Malgun Gothic'], Hans: ['Microsoft YaHei'] }
/** Comes with the app and has the letters of all three. It is read only when a font above is missing. */
const NOTO = 'fonts/NotoSansCJKjp-Regular.otf'

/** The XML parts of an Office file, joined. Other files give an empty text. */
async function officeXml(bytes) {
  const view = new DataView(bytes)
  let end = bytes.byteLength - 22
  while (end >= 0 && view.getUint32(end, true) !== 0x06054b50) end--
  if (end < 0) return ''
  const decoder = new TextDecoder()
  let at = view.getUint32(end + 16, true)
  let left = MAX_XML
  const parts = []
  for (let count = view.getUint16(end + 10, true); count > 0 && view.getUint32(at, true) === 0x02014b50; count--) {
    const [method, packed, size] = [view.getUint16(at + 10, true), view.getUint32(at + 20, true), view.getUint32(at + 24, true)]
    const nameLength = view.getUint16(at + 28, true)
    const name = decoder.decode(new Uint8Array(bytes, at + 46, nameLength))
    const local = view.getUint32(at + 42, true)
    at += 46 + nameLength + view.getUint16(at + 30, true) + view.getUint16(at + 32, true)
    if (!name.endsWith('.xml') || size > left) continue
    left -= size
    const start = local + 30 + view.getUint16(local + 26, true) + view.getUint16(local + 28, true)
    const body = new Blob([new Uint8Array(bytes, start, packed)])
    parts.push(await new Response(method === 8 ? body.stream().pipeThrough(new DecompressionStream('deflate-raw')) : body).text())
  }
  return parts.join('\n')
}

const plain = (name) => name.replaceAll('&amp;', '&').normalize('NFKC').trim()

/** The font families that the document names. A theme lists fonts for 30 scripts; only those in use count. */
function namedFonts(xml, scripts) {
  const themed = /<a:font script="(\w+)" typeface="([^"]*)"\s*\/>/g
  const names = [...xml.matchAll(themed)].filter(([, script]) => scripts.includes(script)).map((match) => match[2])
  const others = /(?:typeface|w:ascii|w:hAnsi|w:eastAsia|w:cs)="([^"+][^"]*)"|<(?:name|rFont) val="([^"]+)"/g
  for (const match of xml.replace(themed, '').matchAll(others)) names.push(match[1] ?? match[2])
  return new Set(names.map(plain).map((name) => ALIASES[name] ?? name))
}

/** Windows' font names in lowercase, and their files. Empty when the host has no list. */
async function installed() {
  const listed = await fetch('system-fonts').then((response) => (response.ok ? response.json() : {}), () => ({}))
  const files = new Map()
  for (const [names, file] of Object.entries(listed)) {
    for (const name of names.replace(/ \([^)]*\)$/, '').split(' & ')) files.set(name.toLowerCase(), file)
  }
  return files
}

const address = (file) => `system-fonts/${encodeURIComponent(file)}`
const regular = (files, families) => families.flatMap((family) => [family, `${family} Regular`]).map((name) => files.get(name.toLowerCase())).find(Boolean)

/** The addresses of the Korean font, its bold face and the Japanese font, for our own editors. */
export async function editorFonts() {
  const files = await installed()
  const find = (families) => {
    const file = regular(files, families)
    return file ? address(file) : NOTO
  }
  return { font: find(FALLBACK.Hang), fontBold: find(['Malgun Gothic Bold']), fontKana: find(FALLBACK.Jpan) }
}

/** `[{ name, bytes, scripts }]` for `window.pageFonts`, which the apps read when they start. */
export async function fontsFor(bytes, isPdf) {
  const files = await installed()
  const xml = await officeXml(bytes)
  // A PDF packs its text away, so it gets a face for every script.
  const scripts = Object.keys(SCRIPTS).filter((script) => isPdf || SCRIPTS[script].test(xml))
  // Han letters look different in each country: the document's own script goes first, then the reader's.
  const order = [...scripts.filter((script) => script !== 'Hans'), ...(language === 'ja' ? ['Jpan', 'Hang'] : ['Hang', 'Jpan']), ...(scripts.includes('Hans') ? ['Hans'] : [])]
  // The address of each font, and the scripts that any text may fall back to it for.
  const wanted = new Map()
  for (const script of new Set(order)) {
    const file = regular(files, FALLBACK[script])
    const source = file ? address(file) : NOTO
    wanted.set(source, [wanted.get(source), script].filter(Boolean).join(' '))
  }
  for (const name of [...namedFonts(xml, scripts), ...order.slice(0, 1).flatMap((script) => FALLBACK[script])]) {
    for (const style of STYLES) {
      const file = files.get(`${name}${style}`.toLowerCase())
      if (file && !wanted.has(address(file))) wanted.set(address(file), '')
    }
  }
  const fonts = []
  let total = 0
  for (const [source, scripts] of wanted) {
    const response = await fetch(source)
    const size = Number(response.headers.get('content-length') ?? 0)
    if (!response.ok || total + size > MAX_BYTES) continue
    const font = new Uint8Array(await response.arrayBuffer())
    total += font.length
    fonts.push({ name: decodeURIComponent(source.split('/').pop()), bytes: font, scripts })
  }
  return fonts
}
