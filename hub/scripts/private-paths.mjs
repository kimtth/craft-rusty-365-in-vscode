/** Keeps this computer's folders, and with them the user name, out of the programs we hand out. */
import { existsSync, readFileSync, readdirSync, writeFileSync } from 'node:fs'
import { homedir } from 'node:os'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const REPO = dirname(dirname(dirname(fileURLToPath(import.meta.url))))
export const CARGO_HOME = process.env.CARGO_HOME || join(homedir(), '.cargo')
const RUSTUP_HOME = process.env.RUSTUP_HOME || join(homedir(), '.rustup')
const SOURCES = join(CARGO_HOME, 'registry', 'src')
// Each folder is named after a package server that this computer uses.
const registries = existsSync(SOURCES) ? readdirSync(SOURCES) : []

/** Compiler flags that shorten local folders. When two match, rustc takes the later one. */
export const remap = [
  [homedir(), 'home'],
  [REPO, '.'],
  [CARGO_HOME, 'cargo'],
  [RUSTUP_HOME, 'rustup'],
  ...registries.map((name) => [join(SOURCES, name), 'crates']),
].map(([from, to]) => `--remap-path-prefix=${from}=${to}`)

const filesBelow = (folder) =>
  readdirSync(folder, { recursive: true, withFileTypes: true })
    .filter((entry) => entry.isFile())
    .map((entry) => join(entry.parentPath, entry.name))

// Programs hold text as UTF-8 and, on Windows, also as UTF-16.
const secrets = [homedir(), homedir().replaceAll('\\', '/'), ...registries.filter((name) => !name.startsWith('index.crates.io'))].flatMap((text) =>
  ['utf8', 'utf16le'].map((encoding) => ({ bytes: Buffer.from(text, encoding), blank: Buffer.from('_'.repeat(text.length), encoding) })),
)

/** Some C code in the crates keeps its source paths despite the compiler flags: overwrite them, byte for byte. */
export function scrubPrivatePaths(folder) {
  for (const file of filesBelow(folder)) {
    const content = readFileSync(file)
    let changed = false
    for (const { bytes, blank } of secrets) {
      for (let at = content.indexOf(bytes); at >= 0; at = content.indexOf(bytes, at + bytes.length)) {
        blank.copy(content, at)
        changed = true
      }
    }
    if (changed) writeFileSync(file, content)
  }
}

/** Throws if a file below `folder` still names one of them. */
export function assertNoPrivatePaths(folder) {
  const found = filesBelow(folder).filter((file) => {
    const content = readFileSync(file)
    return secrets.some(({ bytes }) => content.includes(bytes))
  })
  if (found.length) throw new Error(`these files name folders of this computer:\n${found.join('\n')}`)
}
