// @ts-check
/** Rusty 365 in VS Code: one custom editor for every document format, and Teams. */
const crypto = require('node:crypto')
const fs = require('node:fs')
const http = require('node:http')
const path = require('node:path')
const { execFile, spawn } = require('node:child_process')
const { createInterface } = require('node:readline')
const vscode = require('vscode')

const TYPES = {
  '.html': 'text/html; charset=utf-8', '.js': 'text/javascript; charset=utf-8', '.mjs': 'text/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8', '.json': 'application/json', '.wasm': 'application/wasm', '.svg': 'image/svg+xml',
  '.png': 'image/png', '.gif': 'image/gif', '.jpg': 'image/jpeg', '.xml': 'text/xml; charset=utf-8',
  '.txt': 'text/plain; charset=utf-8', '.ttf': 'font/ttf', '.woff2': 'font/woff2',
}

const FONT_LIST = 'SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Fonts'

/** The fonts installed on this computer: Windows' name of each, and its file. */
function installedFonts() {
  const folder = path.join(process.env.WINDIR ?? 'C:\\Windows', 'Fonts')
  const read = (root) =>
    new Promise((resolve) => execFile('reg.exe', ['query', `${root}\\${FONT_LIST}`], { windowsHide: true, maxBuffer: 1 << 24 }, (_, text) => resolve(text ?? '')))
  return Promise.all([read('HKLM'), read('HKCU')]).then((lists) => {
    const rows = lists.join('\n').matchAll(/^\s+(.+?)\s+REG_SZ\s+(.+?)\s*$/gm)
    // The user's own fonts have a full path, which `resolve` keeps as it is.
    return new Map(Array.from(rows, ([, name, file]) => [name, path.resolve(folder, file)]))
  })
}

/**
 * Serves the web folder to this computer only. The editors need a real origin: a webview cannot
 * frame its own files. The random path keeps other local pages from finding it.
 * Documents never go through this server, only through messages.
 */
class PageServer {
  constructor(folder) {
    this.folder = folder
    this.key = crypto.randomBytes(24).toString('hex')
  }

  /** @returns {Promise<string>} the address of the web folder */
  start() {
    this.address ??= new Promise((resolve, reject) => {
      this.server = http.createServer((request, response) => this.answer(request, response))
      this.server.once('error', reject)
      this.server.listen(0, '127.0.0.1', async () => {
        const { port } = /** @type {import('node:net').AddressInfo} */ (this.server.address())
        const outside = await vscode.env.asExternalUri(vscode.Uri.parse(`http://127.0.0.1:${port}/${this.key}/`))
        resolve(outside.toString(true))
      })
    })
    return this.address
  }

  answer(request, response) {
    const refuse = (status) => response.writeHead(status).end()
    let name
    try {
      name = decodeURIComponent(new URL(request.url, 'http://localhost').pathname)
    } catch {
      return refuse(400)
    }
    const prefix = `/${this.key}/`
    if (request.method !== 'GET' || !name.startsWith(prefix)) return refuse(404)
    const wanted = name.slice(prefix.length)
    if (wanted.startsWith('system-fonts')) return this.font(wanted, response).catch(() => refuse(500))
    const file = path.join(this.folder, wanted)
    if (!file.startsWith(this.folder + path.sep)) return refuse(404)
    this.send(file, response)
  }

  /** The list of installed fonts, or one of the files in it. Nothing else can be read this way. */
  async font(wanted, response) {
    this.fonts ??= installedFonts()
    const fonts = await this.fonts
    if (wanted === 'system-fonts') {
      const list = Object.fromEntries(Array.from(fonts, ([name, file]) => [name, path.basename(file)]))
      return response.writeHead(200, { 'content-type': 'application/json' }).end(JSON.stringify(list))
    }
    const file = [...fonts.values()].find((candidate) => path.basename(candidate) === wanted.slice('system-fonts/'.length))
    if (file) this.send(file, response)
    else response.writeHead(404).end()
  }

  send(file, response) {
    const refuse = (status) => response.writeHead(status).end()
    fs.stat(file, (error, stats) => {
      if (error || !stats.isFile()) return refuse(404)
      response.writeHead(200, {
        'content-type': TYPES[path.extname(file)] ?? 'application/octet-stream',
        'content-length': stats.size,
        'cache-control': 'no-cache',
        'x-content-type-options': 'nosniff',
      })
      fs.createReadStream(file).on('error', () => response.destroy()).pipe(response)
    })
  }

  dispose() {
    this.server?.close()
  }
}

/** A webview that is one frame of the web folder, with messages passed both ways. */
async function showPage(webview, server, page) {
  const address = new URL(page, await server.start())
  const { Light, HighContrastLight } = vscode.ColorThemeKind
  address.searchParams.set('host', 'vscode')
  address.searchParams.set('lang', vscode.env.language)
  address.searchParams.set('theme', [Light, HighContrastLight].includes(vscode.window.activeColorTheme.kind) ? 'light' : 'dark')
  const nonce = crypto.randomBytes(16).toString('hex')
  webview.options = { enableScripts: true }
  webview.html = `<!DOCTYPE html>
<html lang="ko">
<head>
  <meta charset="utf-8">
  <meta http-equiv="Content-Security-Policy" content="default-src 'none'; frame-src ${address.origin}; style-src 'nonce-${nonce}'; script-src 'nonce-${nonce}'">
  <style nonce="${nonce}">html, body { margin: 0; padding: 0; height: 100%; overflow: hidden } iframe { border: 0; width: 100%; height: 100%; display: block }</style>
</head>
<body>
  <iframe src="${address}" title="Rusty 365" allow="clipboard-read; clipboard-write"></iframe>
  <script nonce="${nonce}">
    const host = acquireVsCodeApi()
    const frame = document.querySelector('iframe')
    window.addEventListener('message', (event) => {
      if (event.source === frame.contentWindow) {
        if (event.origin !== ${JSON.stringify(address.origin)}) return
        if (event.data.type === 'key') window.dispatchEvent(new KeyboardEvent('keydown', { ...event.data.event, bubbles: true }))
        else host.postMessage(event.data)
      } else frame.contentWindow.postMessage(event.data, ${JSON.stringify(address.origin)})
    })
  </script>
</body>
</html>`
}

const nameOf = (uri) => path.posix.basename(uri.path)
const showError = (error) => void vscode.window.showErrorMessage(`Rusty 365: ${error?.message ?? error}`)

class Document {
  constructor(uri, bytes) {
    this.uri = uri
    this.bytes = bytes
    this.waiting = []
  }

  dispose() {}
}

const SAVE_TIMEOUT = 60_000

/** @implements {vscode.CustomEditorProvider<Document>} */
class Editors {
  constructor(server) {
    this.server = server
    this.changed = new vscode.EventEmitter()
    this.onDidChangeCustomDocument = this.changed.event
  }

  async openCustomDocument(uri, context) {
    const source = context.backupId ? vscode.Uri.parse(context.backupId) : uri
    return new Document(uri, await vscode.workspace.fs.readFile(source))
  }

  async resolveCustomEditor(document, panel) {
    document.webview = panel.webview
    panel.webview.onDidReceiveMessage((message) => this.receive(document, message).catch(showError))
    await showPage(panel.webview, this.server, 'editor.html?embedded=1')
  }

  async receive(document, message) {
    switch (message.type) {
      case 'loaded':
        return this.load(document)
      case 'dirty':
        document.dirty = message.dirty
        // VS Code clears the mark itself after a save.
        if (message.dirty) this.changed.fire({ document })
        return
      case 'openOutside':
        return void (await vscode.env.openExternal(document.uri))
      case 'reveal':
        return void (await vscode.commands.executeCommand('revealFileInOS', document.uri))
      case 'failed': {
        const error = new Error(`${nameOf(document.uri)}: ${message.error}`)
        const waiting = document.waiting.splice(0)
        if (waiting.length === 0) throw error
        for (const { reject } of waiting) reject(error)
        return
      }
      case 'save': {
        const bytes = new Uint8Array(message.bytes)
        if (message.copy) return this.saveCopy(document, message.name, bytes)
        document.bytes = bytes
        const waiting = document.waiting.splice(0)
        for (const { resolve } of waiting) resolve(bytes)
        // Saved with the editor's own command: let VS Code do the rest, so its mark goes away too.
        if (waiting.length === 0) {
          document.fresh = bytes
          this.changed.fire({ document })
          await vscode.commands.executeCommand('workbench.action.files.save')
        }
      }
    }
  }

  load(document) {
    return document.webview.postMessage({ type: 'open', name: nameOf(document.uri), bytes: exactBuffer(document.bytes) })
  }

  async saveCopy(document, name, bytes) {
    const target = await vscode.window.showSaveDialog({ defaultUri: vscode.Uri.joinPath(document.uri, '..', name) })
    if (!target) return
    await vscode.workspace.fs.writeFile(target, bytes)
    vscode.window.setStatusBarMessage(`저장했습니다: ${nameOf(target)}`, 4000)
  }

  /** The document as the editor has it now. */
  current(document, cancellation) {
    if (document.fresh) {
      const bytes = document.fresh
      document.fresh = undefined
      return Promise.resolve(bytes)
    }
    if (!document.webview || !document.dirty) return Promise.resolve(document.bytes)
    return new Promise((resolve, reject) => {
      document.waiting.push({ resolve, reject })
      cancellation?.onCancellationRequested(() => reject(new vscode.CancellationError()))
      setTimeout(() => reject(new Error(`${nameOf(document.uri)}: 저장이 끝나지 않았습니다`)), SAVE_TIMEOUT)
      document.webview.postMessage({ type: 'save' })
    })
  }

  async saveCustomDocument(document, cancellation) {
    await vscode.workspace.fs.writeFile(document.uri, await this.current(document, cancellation))
  }

  async saveCustomDocumentAs(document, target, cancellation) {
    await vscode.workspace.fs.writeFile(target, await this.current(document, cancellation))
  }

  async revertCustomDocument(document) {
    document.bytes = await vscode.workspace.fs.readFile(document.uri)
    await this.load(document)
  }

  async backupCustomDocument(document, context) {
    // The last saved bytes only: asking the editor for the current ones would mark it as saved.
    await vscode.workspace.fs.createDirectory(vscode.Uri.joinPath(context.destination, '..'))
    await vscode.workspace.fs.writeFile(context.destination, document.bytes)
    return { id: context.destination.toString(), delete: () => vscode.workspace.fs.delete(context.destination).then(undefined, () => {}) }
  }
}

/** The bytes alone: a view into a larger buffer would send all of it. */
const exactBuffer = (bytes) => bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength)

/** The Teams service, started with the first request and shared by every Teams page. */
class Teams {
  constructor(program, downloads, server) {
    this.program = program
    this.downloads = downloads
    this.server = server
    this.pages = new Set()
  }

  request(request) {
    if (!this.service) {
      const demo = vscode.workspace.getConfiguration('rusty365').get('teams.demo')
      const service = spawn(this.program, demo ? ['--demo'] : [], { stdio: ['pipe', 'pipe', 'ignore'], windowsHide: true })
      const ended = () => {
        if (this.service !== service) return
        this.service = undefined
        this.send({ event: 'connection', data: 'offline' })
      }
      service.on('error', (error) => {
        showError(error)
        ended()
      })
      service.on('exit', ended)
      service.stdin.on('error', ended)
      createInterface({ input: service.stdout }).on('line', (line) => this.send(JSON.parse(line)))
      this.service = service
    }
    this.service.stdin.write(`${JSON.stringify(request)}\n`)
  }

  send(message) {
    for (const webview of this.pages) webview.postMessage({ type: 'teams', message })
  }

  /** `count` shows how many chats and channels are unread. */
  async show(webview, view, onDispose, count = () => {}) {
    this.pages.add(webview)
    onDispose(() => this.pages.delete(webview))
    webview.onDidReceiveMessage((message) => (message.type === 'unread' ? count(message.chats + message.teams) : this.receive(webview, message).catch(showError)))
    await showPage(webview, this.server, `teams.html?view=${view}`)
  }

  async receive(webview, message) {
    if (message.type === 'loaded') await webview.postMessage({ type: 'hello' })
    if (message.type === 'teams') this.request(message.request)
    if (message.type === 'openUrl' && /^(https?|mailto):/i.test(message.url)) await vscode.env.openExternal(vscode.Uri.parse(message.url))
    if (message.type === 'openFile') {
      const folder = vscode.Uri.joinPath(this.downloads, crypto.randomUUID())
      const file = vscode.Uri.joinPath(folder, path.basename(message.name).replace(/[<>:"/\\|?*]/g, '_'))
      await vscode.workspace.fs.createDirectory(folder)
      await vscode.workspace.fs.writeFile(file, new Uint8Array(message.bytes))
      await vscode.commands.executeCommand('vscode.open', file, vscode.ViewColumn.Beside)
    }
  }

  dispose() {
    this.service?.stdin.end()
  }
}

const NEW_FORMATS = [
  ['docx', 'Word 문서'], ['xlsx', 'Excel 통합 문서'], ['pptx', 'PowerPoint 프레젠테이션'], ['hwp', '한글 문서'],
  ['xmind', '마인드맵'], ['drawio', '다이어그램'], ['whiteboard', '화이트보드'],
]

async function createDocument(web) {
  const format = await vscode.window.showQuickPick(NEW_FORMATS.map(([extension, label]) => ({ label, description: `.${extension}`, extension })), { title: '새 문서' })
  if (!format) return
  const folder = vscode.workspace.workspaceFolders?.[0]?.uri
  const target = await vscode.window.showSaveDialog({
    defaultUri: folder && vscode.Uri.joinPath(folder, `새 문서.${format.extension}`),
    filters: { [format.label]: [format.extension] },
  })
  if (!target) return
  const blank = path.join(web, 'blank', `blank.${format.extension}`)
  // Formats without a blank file start from empty bytes; their editors fill them.
  await vscode.workspace.fs.writeFile(target, fs.existsSync(blank) ? fs.readFileSync(blank) : new Uint8Array())
  await vscode.commands.executeCommand('vscode.openWith', target, 'rusty365.document')
}

/** @param {vscode.ExtensionContext} context */
function activate(context) {
  const web = context.asAbsolutePath('web')
  const server = new PageServer(web)
  const teams = new Teams(context.asAbsolutePath(path.join('bin', 'rusty-365-teams.exe')), vscode.Uri.joinPath(context.globalStorageUri, 'downloads'), server)
  const options = { webviewOptions: { retainContextWhenHidden: true }, supportsMultipleEditorsPerDocument: false }
  const teamsPanel = async (view) => {
    const panel = vscode.window.createWebviewPanel('rusty365.teams', view === 'calendar' ? '일정' : 'Teams', vscode.ViewColumn.Active, { retainContextWhenHidden: true })
    await teams.show(panel.webview, view, (dispose) => panel.onDidDispose(dispose))
  }
  context.subscriptions.push(
    server,
    teams,
    // One provider each: VS Code sends a provider's changes only to its own documents.
    vscode.window.registerCustomEditorProvider('rusty365.document', new Editors(server), options),
    vscode.window.registerCustomEditorProvider('rusty365.source', new Editors(server), options),
    vscode.window.registerWebviewViewProvider(
      'rusty365.teamsView',
      {
        resolveWebviewView: (view) =>
          teams.show(
            view.webview,
            'chat',
            (dispose) => view.onDidDispose(dispose),
            (unread) => (view.badge = unread ? { value: unread, tooltip: `${unread}` } : undefined),
          ),
      },
      { webviewOptions: { retainContextWhenHidden: true } },
    ),
    vscode.commands.registerCommand('rusty365.openTeams', () => teamsPanel('chat').catch(showError)),
    vscode.commands.registerCommand('rusty365.openActivity', () => teamsPanel('activity').catch(showError)),
    vscode.commands.registerCommand('rusty365.openCalendar', () => teamsPanel('calendar').catch(showError)),
    vscode.commands.registerCommand('rusty365.newDocument', () => createDocument(web).catch(showError)),
  )
}

module.exports = { activate }
