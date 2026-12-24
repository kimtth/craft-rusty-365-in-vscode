/**
 * Lists the third-party projects that have something newer than the version Rusty Office uses.
 * It only reads: nothing is downloaded or changed.
 *
 *   node scripts/check-updates.mjs
 */
import { execFile } from 'node:child_process'
import { existsSync, readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { promisify } from 'node:util'

const HUB = dirname(dirname(fileURLToPath(import.meta.url)))
const IEUM = join(HUB, 'vendor', 'ieumoffice', 'vendor')

const read = (...path) => readFileSync(join(...path), 'utf8')

// The pins are read from the files that the build uses, so this list cannot fall behind them.
const build = read(HUB, 'scripts', 'build-web.mjs')
const commits = [
  ...JSON.parse(read(HUB, 'vendor', 'sources.json')),
  ...[...build.matchAll(/checkout\('([\w-]+)', '([^']+)', '([0-9a-f]{40})'/g)].map(([, name, url, commit]) => ({ name, url, commit })),
  { name: 'noto-cjk', url: 'https://github.com/notofonts/noto-cjk', commit: /NOTO_COMMIT = '([0-9a-f]{40})'/.exec(build)[1] },
]
const tags = [
  { name: 'rhwp', url: 'https://github.com/edwardkim/rhwp', tag: JSON.parse(read(IEUM, 'rhwp-core', 'package.json')).rhwp.tag },
  { name: 'draw.io', url: 'https://github.com/jgraph/drawio', tag: JSON.parse(read(IEUM, 'drawio', 'drawio.json')).version },
]

const remote = async (...args) =>
  (await promisify(execFile)('git', ['ls-remote', ...args], { timeout: 60_000, maxBuffer: 8 * 1024 * 1024 })).stdout

/** The highest vX.Y.Z tag. Previews such as v1.0.0-beta are left out. */
async function newestTag(url) {
  const found = [...(await remote('--tags', '--refs', url)).matchAll(/refs\/tags\/(v\d+\.\d+\.\d+)$/gm)].map((match) => match[1])
  return found.sort((a, b) => a.localeCompare(b, 'en', { numeric: true })).at(-1)
}

/** The version number of a copied project. The other projects have none here. */
function versionOf(name) {
  const file = join(HUB, 'vendor', name, 'Cargo.toml')
  return existsSync(file) ? /^version\s*=\s*"([^"]+)"/m.exec(read(file))?.[1] : undefined
}

async function check({ name, url, commit, tag }) {
  const version = versionOf(name)
  const row = { name, used: tag ?? commit.slice(0, 7), newest: '?', version: version ?? '-', release: '-', status: 'check failed', compare: '' }
  try {
    const used = tag ?? commit
    const newest = tag ? await newestTag(url) : (await remote(url, 'HEAD')).split('\t')[0]
    if (version) row.release = (await newestTag(url))?.slice(1) ?? '-'
    row.newest = tag ? newest : newest.slice(0, 7)
    row.status = newest === used ? 'up to date' : 'update'
    if (newest !== used) row.compare = `${url}/compare/${used}...${newest}`
  } catch (error) {
    process.exitCode = 1
    row.compare = (error.stderr || error.message).trim()
  }
  return row
}

const results = await Promise.all([...commits, ...tags].map(check))
const columns = ['name', 'used', 'newest', 'version', 'release', 'status']
const width = (key) => Math.max(key.length, ...results.map((result) => result[key].length))
for (const row of [Object.fromEntries(columns.map((key) => [key, key])), ...results]) {
  console.log(columns.map((key) => row[key].padEnd(width(key))).join('  '))
}
for (const { name, compare } of results) if (compare) console.log(`\n${name}: ${compare}`)
