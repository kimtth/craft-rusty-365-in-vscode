/**
 * Packs the VS Code extension into dist/rusty-365-win32-x64.vsix.
 * Run `npm run build:web` and `npm run build:release` first.
 */
import { spawnSync } from 'node:child_process'
import { copyFileSync, cpSync, existsSync, mkdirSync, rmSync } from 'node:fs'
import { join } from 'node:path'
import { assertNoPrivatePaths, scrubPrivatePaths } from './private-paths.mjs'

const HUB = join(import.meta.dirname, '..')
const ROOT = join(HUB, '..')
const STAGE = join(HUB, 'dist', 'vsix')
const PACKAGE = join(HUB, 'dist', 'rusty-365-win32-x64.vsix')
const WEB = join(HUB, 'dist', 'web')
const TEAMS = join(HUB, 'target', 'release', 'rusty-365-teams.exe')

for (const needed of [join(WEB, 'editor.html'), TEAMS]) if (!existsSync(needed)) throw new Error(`build this first: ${needed}`)

rmSync(STAGE, { recursive: true, force: true })
mkdirSync(join(STAGE, 'bin'), { recursive: true })
for (const file of ['package.json', 'extension.js', 'teams.svg', 'icon.png']) copyFileSync(join(HUB, 'vscode', file), join(STAGE, file))
for (const file of ['NOTICE.md', 'LICENSE-MIT', 'LICENSE-APACHE']) copyFileSync(join(ROOT, file), join(STAGE, file))
copyFileSync(TEAMS, join(STAGE, 'bin', 'rusty-365-teams.exe'))
cpSync(WEB, join(STAGE, 'web'), { recursive: true })
scrubPrivatePaths(STAGE)
assertNoPrivatePaths(STAGE)

const vsce = join(HUB, 'node_modules', '@vscode', 'vsce', 'vsce')
const options = ['package', '--target', 'win32-x64', '--no-dependencies', '--allow-missing-repository', '--skip-license', '--out', PACKAGE]
const { status, error } = spawnSync(process.execPath, [vsce, ...options], { cwd: STAGE, stdio: 'inherit' })
if (error) throw error
if (status !== 0) process.exit(status ?? 1)
rmSync(STAGE, { recursive: true, force: true })
console.log(PACKAGE)
