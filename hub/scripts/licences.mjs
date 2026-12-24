/**
 * Puts the licence texts of everything Rusty Office ships into dist/web/licenses: the copied projects,
 * and the Rust libraries compiled into the editors and the programs.
 */
import { execFileSync } from 'node:child_process'
import { cpSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'

const LICENCE = /^(licen[cs]es?|copying|notice|copyright|unlicense|attribution|ofl)([-._].*)?$/i

/** The licence files and folders directly in `folder`. */
const licencesIn = (folder) => (existsSync(folder) ? readdirSync(folder).filter((name) => LICENCE.test(name)) : [])

function filesIn(path) {
  return statSync(path).isDirectory() ? readdirSync(path).flatMap((name) => filesIn(join(path, name))) : [path]
}

function projects(hub, out) {
  const vendor = join(hub, 'vendor')
  const folders = {
    wordcraft: join(vendor, 'wordcraft'),
    gridcraft: join(vendor, 'gridcraft'),
    deckcraft: join(vendor, 'deckcraft'),
    pdfcraft: join(vendor, 'pdfcraft'),
    'rusty-teams': join(vendor, 'rusty-teams'),
    ieumoffice: join(vendor, 'ieumoffice'),
    drawio: join(vendor, 'ieumoffice', 'vendor', 'drawio'),
    'craft-i18n': join(hub, '.cache', 'craft-i18n'),
    inter: join(hub, '.cache', 'craft-fonts', 'fonts', 'inter'),
  }
  for (const [name, folder] of Object.entries(folders)) {
    const found = licencesIn(folder)
    if (!found.length) throw new Error(`no licence found for ${name} in ${folder}`)
    for (const file of found) cpSync(join(folder, file), join(out, name, file), { recursive: true })
  }
}

/** The third-party crates that `roots` link in, without build-only and test-only ones. */
function crates(folder, target, roots) {
  const text = execFileSync('cargo', ['metadata', '--format-version', '1', '--locked', '--filter-platform', target], { cwd: folder, maxBuffer: 1 << 28 })
  const { packages, resolve } = JSON.parse(text)
  const nodes = new Map(resolve.nodes.map((node) => [node.id, node]))
  const byId = new Map(packages.map((entry) => [entry.id, entry]))
  const seen = new Set()
  const queue = packages.filter((entry) => roots.includes(entry.name) && !entry.source).map((entry) => entry.id)
  if (queue.length !== roots.length) throw new Error(`${folder}: not every one of ${roots.join(', ')} was found`)
  while (queue.length) {
    const id = queue.pop()
    if (seen.has(id)) continue
    seen.add(id)
    for (const dep of nodes.get(id).deps) if (dep.dep_kinds.some((kind) => kind.kind === null)) queue.push(dep.pkg)
  }
  return [...seen].map((id) => byId.get(id)).filter((entry) => entry.source)
}

/** A crate from Git may keep its licence at the top of the repository, not in its own folder. */
function crateLicences(entry) {
  let folder = dirname(entry.manifest_path)
  for (;;) {
    const found = licencesIn(folder)
    if (found.length) return found.flatMap((name) => filesIn(join(folder, name)))
    if (!entry.source.startsWith('git+') || existsSync(join(folder, '.git')) || dirname(folder) === folder) return []
    folder = dirname(folder)
  }
}

const MIT = `Permission is hereby granted, free of charge, to any person obtaining a copy of this software and
associated documentation files (the "Software"), to deal in the Software without restriction,
including without limitation the rights to use, copy, modify, merge, publish, distribute,
sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial
portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT
NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND
NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM,
DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT
OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.`

/** For crates that ship no licence file: the standard text of one licence each of them offers. */
function standardTexts(hub, all, bare, texts) {
  const borrowed = (title) => [...texts.keys()].find((text) => text.startsWith(title))
  const standard = {
    'Apache-2.0': readFileSync(join(hub, '..', 'LICENSE-APACHE'), 'utf8').replace(/\r\n/g, '\n').trim(),
    MIT,
    'MPL-2.0': borrowed('Mozilla Public License Version 2.0'),
    'BSD-3-Clause': readFileSync(join(hub, 'scripts', 'BSD-3-Clause.txt'), 'utf8').trim(),
  }
  const groups = new Map()
  for (const name of bare) {
    const entry = all.get(name)
    const id = Object.keys(standard).find((key) => entry.license?.includes(key))
    if (!id || !standard[id]) throw new Error(`no licence text for ${name}: ${entry.license}`)
    const user = entry.authors.length ? `${name} (copyright ${entry.authors.join(', ')})` : name
    groups.set(id, [...(groups.get(id) ?? []), user])
  }
  return [...groups].map(([id, users]) => `${'='.repeat(80)}\n${id}, used by: ${users.join(', ')}\n\n${standard[id]}`)
}

function rustCrates(hub, out) {
  const wasm = 'wasm32-unknown-unknown'
  const builds = [
    [join(hub, 'crates', 'editors'), wasm, ['hub-editors']],
    ...['wordcraft', 'gridcraft', 'deckcraft', 'pdfcraft'].map((name) => [join(hub, 'vendor', name), wasm, [`${name}-web`]]),
    [hub, 'x86_64-pc-windows-msvc', ['rusty-office', 'teams-service']],
  ]
  const all = new Map()
  for (const build of builds) for (const entry of crates(...build)) all.set(`${entry.name} ${entry.version}`, entry)

  const names = [...all.keys()].sort()
  const texts = new Map()
  for (const name of names) {
    for (const file of crateLicences(all.get(name))) {
      const text = readFileSync(file, 'utf8').replace(/\r\n/g, '\n').trim()
      texts.set(text, (texts.get(text) ?? new Set()).add(name))
    }
  }
  const list = names.map((name) => `${name}: ${all.get(name).license ?? 'see its licence text'} <${all.get(name).repository ?? all.get(name).source}>`)
  const blocks = [...texts].map(([text, users]) => `${'='.repeat(80)}\nUsed by: ${[...users].join(', ')}\n\n${text}`)
  blocks.push(...standardTexts(hub, all, names.filter((name) => ![...texts.values()].some((users) => users.has(name))), texts))
  writeFileSync(join(out, 'rust-crates.txt'), `Rust libraries in Rusty Office\n\n${list.join('\n')}\n\n${blocks.join('\n\n')}\n`)
}

export function licences(hub, web) {
  const out = join(web, 'licenses')
  rmSync(out, { recursive: true, force: true })
  mkdirSync(out, { recursive: true })
  projects(hub, out)
  rustCrates(hub, out)
}
