/** The Hangul editor: rhwp-studio in a frame, driven through its own embed SDK. */
import { createEditor } from './rhwp/sdk/index.js'

const SIGNATURE = new TextEncoder().encode('HWP Document File')
const FLAGS_OFFSET = 36
const PASSWORD_FLAG = 2

/** A password-protected HWP file says so in its header; saving here would drop the password. */
function hasPassword(bytes) {
  const at = bytes.findIndex((_, start) => SIGNATURE.every((byte, index) => bytes[start + index] === byte))
  return at >= 0 && (bytes[at + FLAGS_OFFSET] & PASSWORD_FLAG) !== 0
}

export async function openStudio({ t, stage, file, save, dirty, fail }) {
  const editor = await createEditor(stage, { studioUrl: new URL('rhwp/index.html', location.href).href })
  let name = ''
  let locked = false

  async function open(next) {
    name = next.name
    const bytes = new Uint8Array(next.bytes)
    locked = hasPassword(bytes)
    await editor.loadFile(bytes, name, { skipUnsavedGuard: true })
    dirty(false)
  }

  async function write() {
    if (locked) throw new Error(t('암호가 걸린 문서는 저장할 수 없습니다. 저장하면 암호가 사라집니다.'))
    const hwpx = name.toLowerCase().endsWith('.hwpx')
    if (!hwpx && !(await editor.exportHwpVerify()).recovered) {
      throw new Error(t('저장한 내용을 다시 열 수 없어 원본을 그대로 두었습니다.'))
    }
    const bytes = await (hwpx ? editor.exportHwpx() : editor.exportHwp())
    save(name, bytes.slice().buffer, false)
    await editor.notifySaved(name)
    dirty(false)
  }
  const saveNow = () => write().catch((error) => fail(error.message, true))

  await open(file)
  editor.onDocumentChanged(() => dirty(true))
  // The studio's own Save would download a copy; Ctrl+S has to save the opened file.
  const frame = stage.querySelector('iframe')
  frame.contentWindow.addEventListener('rusty-office:changed', () => dirty(true))
  frame.contentWindow.addEventListener(
    'keydown',
    (event) => {
      if (!(event.ctrlKey || event.metaKey) || event.shiftKey || event.altKey || event.code !== 'KeyS') return
      event.preventDefault()
      event.stopImmediatePropagation()
      saveNow()
    },
    true,
  )
  frame.focus()
  return { open, save: saveNow }
}
