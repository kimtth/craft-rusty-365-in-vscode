/**
 * Builds the web part of Rusty Office into dist/web. The desktop app and the VS Code extension both
 * serve that folder.
 *
 *   node scripts/build-web.mjs                 every part
 *   node scripts/build-web.mjs page hubedit    only these parts
 */
import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { copyFileSync, cpSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'
import { licences } from './licences.mjs'
import { remap } from './private-paths.mjs'

const HUB = dirname(dirname(fileURLToPath(import.meta.url)))
const VENDOR = join(HUB, 'vendor')
const CACHE = join(HUB, '.cache')
const OUT = join(HUB, 'dist', 'web')
const TARGET = 'wasm32-unknown-unknown'
const IEUM = join(VENDOR, 'ieumoffice')

const run = (program, args, options = {}) => execFileSync(program, args, { stdio: 'inherit', ...options })
const lockedVersion = (folder, name) =>
  new RegExp(`name = "${name}"\\r?\\nversion = "([^"]+)"`).exec(readFileSync(join(folder, 'Cargo.lock'), 'utf8'))[1]

/** A git checkout of one commit in the cache, with only some folders. */
function checkout(name, url, commit, paths) {
  const folder = join(CACHE, name)
  const git = (...args) => run('git', ['-C', folder, ...args])
  if (!existsSync(join(folder, '.git'))) {
    mkdirSync(folder, { recursive: true })
    git('init', '--quiet')
    git('remote', 'add', 'origin', url)
  }
  const head = () => execFileSync('git', ['-C', folder, 'rev-parse', '-q', '--verify', 'HEAD'], { encoding: 'utf8', stdio: 'pipe' }).trim()
  let current = ''
  try {
    current = head()
  } catch {
    // A new checkout has no commit yet.
  }
  git('sparse-checkout', 'set', '--no-cone', ...paths)
  if (current !== commit) {
    git('fetch', '--quiet', '--depth', '1', '--filter=blob:none', 'origin', commit)
    git('checkout', '--quiet', commit)
  }
  return folder
}

/** wasm-bindgen must have exactly the version the crate was built with. */
function wasmBindgen(version) {
  const root = join(CACHE, `wasm-bindgen-${version}`)
  const program = join(root, 'bin', process.platform === 'win32' ? 'wasm-bindgen.exe' : 'wasm-bindgen')
  if (!existsSync(program)) {
    run('cargo', ['install', 'wasm-bindgen-cli', '--version', version, '--locked', '--root', root, '--target-dir', join(HUB, 'target', 'tools')])
  }
  return program
}

/** Only the font the editors embed, for Latin menus. Other fonts come from Windows, or from the Noto file. */
function fonts() {
  const folder = checkout('craft-fonts', 'https://github.com/storytold/craft-fonts', '0a3de2629c4138c3afc0edba320e4cd3748d5300', [
    '/fonts/*.txt',
    '/fonts/inter/',
  ])
  const small = join(CACHE, 'fonts')
  rmSync(small, { recursive: true, force: true })
  cpSync(join(folder, 'fonts'), join(small, 'fonts'), { recursive: true })
  for (const name of ['manifest.txt', 'latin-manifest.txt']) {
    const rows = readFileSync(join(folder, 'fonts', name), 'utf8').split(/\r?\n/).filter((row) => /^Inter \|/.test(row))
    writeFileSync(join(small, 'fonts', name), `${rows.join('\n')}\n`)
  }
  rmSync(join(small, 'fonts', 'simplified-chinese-manifest.txt'), { force: true })
  return small
}

/** The Craft apps' menus in Korean and Japanese. `i18n/` adds the catalogs that craft-i18n does not have. */
function translations() {
  const folder = checkout('craft-i18n', 'https://github.com/storytold/craft-i18n', '78acd5c5d75aac578ecf81d4a1bb05b77e2d185e', [
    '/LICENSE*',
    '/locales/ko/',
    '/locales/ja/',
  ])
  const all = join(CACHE, 'i18n')
  rmSync(all, { recursive: true, force: true })
  cpSync(join(folder, 'locales'), join(all, 'locales'), { recursive: true })
  cpSync(join(HUB, 'i18n'), join(all, 'locales'), { recursive: true })
  return all
}

/**
 * The Craft apps build for speed, which makes over 100 MB of code each. Small code loads faster;
 * only the crates that draw every frame stay optimised for speed.
 */
const DRAWING = ['vello_cpu', 'vello_common', 'epaint', 'egui']
const profile = [
  'profile.release.opt-level="s"',
  ...DRAWING.map((name) => `profile.release.package.${name}.opt-level=3`),
].flatMap((setting) => ['--config', setting])

/** Compiles one egui app and writes `apps/<app>/<app>.js` and its `.wasm`. */
function app(name, folder, binary, crate = binary) {
  const target = join(HUB, 'target', name)
  // As a setting, not RUSTFLAGS, so that it adds to the flags an app sets for itself.
  const paths = `target.${TARGET}.rustflags=${JSON.stringify(remap)}`
  run('cargo', ['build', '--locked', '--release', '--target', TARGET, '-p', crate, '--bin', binary, ...profile, '--config', paths], {
    cwd: folder,
    env: { ...process.env, RUSTFLAGS: undefined, CARGO_TARGET_DIR: target, CRAFT_FONTS_DIR: fonts(), CRAFT_I18N_DIR: translations() },
  })
  const out = join(OUT, 'apps', name)
  rmSync(out, { recursive: true, force: true })
  const wasm = join(target, TARGET, 'release', `${binary}.wasm`)
  run(wasmBindgen(lockedVersion(folder, 'wasm-bindgen')), [
    wasm, '--target', 'web', '--no-typescript', '--remove-name-section', '--remove-producers-section', '--weak-refs', '--out-dir', out, '--out-name', name,
  ])
  console.log(`${name}: ${Math.round(statSync(join(out, `${name}_bg.wasm`)).size / 1e6)} MB`)
}

/** The Hangul editor: the studio's source at the engine's own tag, with the engine IeumOffice patched. */
async function rhwp() {
  const core = join(IEUM, 'vendor', 'rhwp-core')
  const { commit } = JSON.parse(readFileSync(join(core, 'package.json'), 'utf8')).rhwp
  const source = checkout('rhwp', 'https://github.com/edwardkim/rhwp', commit, [
    '/LICENSE',
    '/rhwp-studio/index.html',
    '/rhwp-studio/src/',
    '/rhwp-studio/public/',
    '!/rhwp-studio/public/fonts',
    '!/rhwp-studio/public/samples',
    '/npm/editor/*.js',
    '/npm/hwpctrl-ocx/src/',
    '/rhwp-shared/',
    '/assets/fonts/enclosed-pua-metrics.json',
    '/src/renderer/square_gradient.sksl',
  ])
  const studio = join(source, 'rhwp-studio')
  const engine = {
    name: 'rhwp-engine',
    resolveId(id, importer) {
      const file = importer && /[\\/]rhwp-shared[\\/]/.test(importer) && /^(?:\.\.\/)+pkg\/(.+)$/.exec(id)?.[1]
      return file ? join(core, file) : null
    },
  }
  // The studio's own change event leaves out what the user types, so its unsaved mark reports instead.
  const changes = {
    name: 'rusty-office-changes',
    enforce: 'pre',
    transform(code, id) {
      if (!/core[\\/]document-dirty-state\.ts$/.test(id)) return null
      const mark = 'markDirty(reason?: string): void {'
      if (!code.includes(mark)) throw new Error('rhwp changed: review the change event')
      return code.replace(mark, `${mark} window.dispatchEvent(new Event('rusty-office:changed'));`)
    },
  }
  const { build } = await import('vite')
  await build({
    configFile: false,
    root: studio,
    base: './',
    logLevel: 'warn',
    define: {
      __APP_VERSION__: JSON.stringify(JSON.parse(readFileSync(join(core, 'package.json'), 'utf8')).version),
      // Nothing is fetched from the internet, and the studio's own AI assistant stays out.
      __RHWP_DISABLE_EXTERNAL_WEBFONTS__: 'true',
      __RHWP_HWPCTRL__: 'false',
      __RHWP_AI__: 'false',
    },
    resolve: {
      alias: {
        '@': join(studio, 'src'),
        '@wasm': core,
        '@rhwp/hwpctrl/studio-plugin': join(source, 'npm', 'hwpctrl-ocx', 'src', 'studio-plugin.mjs'),
      },
    },
    plugins: [changes, engine],
    worker: { format: 'es', plugins: () => [engine] },
    build: { outDir: join(OUT, 'rhwp'), emptyOutDir: true, chunkSizeWarningLimit: 4096 },
  })
  cpSync(join(source, 'npm', 'editor'), join(OUT, 'rhwp', 'sdk'), { recursive: true, filter: (path) => !/\.(md|json|ts)$|tests/.test(path) })
  copyFileSync(join(source, 'LICENSE'), join(OUT, 'rhwp', 'LICENSE'))
  copyFileSync(join(core, 'THIRD_PARTY_LICENSES.md'), join(OUT, 'rhwp', 'THIRD_PARTY_LICENSES.md'))

  const module = await import(pathToFileURL(join(core, 'rhwp.js')).href)
  await module.default({ module_or_path: readFileSync(join(core, 'rhwp_bg.wasm')) })
  const blank = module.HwpDocument.createEmpty()
  blank.createBlankDocument()
  mkdirSync(join(OUT, 'blank'), { recursive: true })
  writeFileSync(join(OUT, 'blank', 'blank.hwp'), blank.exportHwp())
}

/**
 * The copy of draw.io has no routing core (LGPL), but draw.io would still call it on every move of a
 * shape and stop with an error. This keeps that part from starting. The AI menus stay off.
 */
const DRAWIO_START = `
// Rusty Office
{
  let routing
  Object.defineProperty(window, 'LibavoidRouting', {
    configurable: true,
    get: () => routing,
    set: (value) => {
      routing = value
      if (value) Object.defineProperty(value, 'installAutoRouting', { get: () => null, set: () => {} })
    },
  })
  window.DRAWIO_CONFIG = { enableAi: false, compressXml: false }
}
`

function drawio() {
  run('node', [join(IEUM, 'vendor', 'drawio', 'prepare.mjs'), '--out', join(OUT, 'drawio')])
  const start = join(OUT, 'drawio', 'js', 'PreConfig.js')
  const text = readFileSync(start, 'utf8')
  if (!text.includes(DRAWIO_START)) writeFileSync(start, text + DRAWIO_START)
}

const NOTO_COMMIT = '165c01b46ea533872e002e0785ff17e44f6d97d8'
/** One font with Korean, Japanese and Chinese letters, for a computer without those Windows fonts. */
const NOTO = [
  ['NotoSansCJKjp-Regular.otf', 'Sans/OTF/Japanese/NotoSansCJKjp-Regular.otf', '68a3fc98800b2a27b371f2fb79991daf3633bd89309d4ffaa6946fd587f375b5'],
  ['NotoSansCJK-LICENSE.txt', 'LICENSE', '6a73f9541c2de74158c0e7cf6b0a58ef774f5a780bf191f2d7ec9cc53efe2bf2'],
]

/** Our own pages, the fallback font and the files new documents start from. */
async function page() {
  mkdirSync(OUT, { recursive: true })
  rmSync(join(OUT, 'icons'), { recursive: true, force: true })
  cpSync(join(VENDOR, 'rusty-teams', 'crates', 'app', 'assets', 'symbols'), join(OUT, 'icons'), { recursive: true })
  cpSync(join(HUB, 'web'), OUT, { recursive: true })
  const pictures = join(IEUM, 'apps', 'shell', 'src', 'renderer', 'src', 'assets')
  mkdirSync(join(OUT, 'files'), { recursive: true })
  for (const file of readdirSync(pictures)) if (/^file-.*\.svg$/.test(file)) copyFileSync(join(pictures, file), join(OUT, 'files', file))
  mkdirSync(join(OUT, 'fonts'), { recursive: true })
  for (const [name, path, hash] of NOTO) {
    const kept = join(CACHE, name)
    if (!existsSync(kept)) {
      const response = await fetch(`https://raw.githubusercontent.com/notofonts/noto-cjk/${NOTO_COMMIT}/${path}`)
      if (!response.ok) throw new Error(`${name}: ${response.status}`)
      writeFileSync(kept, Buffer.from(await response.arrayBuffer()))
    }
    const actual = createHash('sha256').update(readFileSync(kept)).digest('hex')
    if (actual !== hash) throw new Error(`${name} has another content: ${actual}`)
    copyFileSync(kept, join(OUT, 'fonts', name))
  }
  cpSync(join(IEUM, 'apps', 'shell', 'build', 'shell-new'), join(OUT, 'blank'), { recursive: true })
}

const PARTS = {
  page,
  hubedit: () => app('hubedit', join(HUB, 'crates', 'editors'), 'hub-editors-web', 'hub-editors'),
  wordcraft: () => app('wordcraft', join(VENDOR, 'wordcraft'), 'wordcraft-web'),
  gridcraft: () => app('gridcraft', join(VENDOR, 'gridcraft'), 'gridcraft-web'),
  deckcraft: () => app('deckcraft', join(VENDOR, 'deckcraft'), 'deckcraft-web'),
  pdfcraft: () => app('pdfcraft', join(VENDOR, 'pdfcraft'), 'pdfcraft-web'),
  rhwp,
  drawio,
  licences: () => licences(HUB, OUT),
}

const wanted = process.argv.slice(2)
const unknown = wanted.filter((name) => !(name in PARTS))
if (unknown.length) throw new Error(`unknown part: ${unknown.join(', ')}. Parts: ${Object.keys(PARTS).join(', ')}`)
for (const name of wanted.length ? wanted : Object.keys(PARTS)) {
  console.log(`== ${name}`)
  await PARTS[name]()
}
