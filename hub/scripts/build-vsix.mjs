/**
 * Packs the VS Code extension into dist/rusty-office-win32-x64.vsix.
 * Run `npm run build:web` first. The extension edits documents only, so the Teams pages and program stay out.
 */
import { spawnSync } from 'node:child_process'
import { copyFileSync, cpSync, existsSync, mkdirSync, rmSync } from 'node:fs'
import { basename, join } from 'node:path'
import { assertNoPrivatePaths, scrubPrivatePaths } from './private-paths.mjs'

const HUB = join(import.meta.dirname, '..')
const ROOT = join(HUB, '..')
const EXTENSION = join(HUB, 'vscode')
const STAGE = join(HUB, 'dist', 'vsix')
const PACKAGE = join(HUB, 'dist', 'rusty-office-win32-x64.vsix')
const WEB = join(HUB, 'dist', 'web')

if (!existsSync(join(WEB, 'editor.html'))) throw new Error(`build this first: ${join(WEB, 'editor.html')}`)

rmSync(STAGE, { recursive: true, force: true })
mkdirSync(STAGE, { recursive: true })
for (const file of ['package.json', 'package.nls.json', 'package.nls.ko.json', 'package.nls.ja.json', 'extension.js', 'icon.png', 'activity.svg', 'README.md']) copyFileSync(join(EXTENSION, file), join(STAGE, file))
cpSync(join(EXTENSION, 'l10n'), join(STAGE, 'l10n'), { recursive: true })
for (const file of ['NOTICE.md', 'LICENSE-MIT', 'LICENSE-APACHE']) copyFileSync(join(ROOT, file), join(STAGE, file))
cpSync(WEB, join(STAGE, 'web'), { recursive: true, filter: (source) => !basename(source).startsWith('teams.') })
scrubPrivatePaths(STAGE)
assertNoPrivatePaths(STAGE)

const vsce = join(HUB, 'node_modules', '@vscode', 'vsce', 'vsce')
const options = ['package', '--target', 'win32-x64', '--no-dependencies', '--skip-license', '--out', PACKAGE]
const { status, error } = spawnSync(process.execPath, [vsce, ...options], { cwd: STAGE, stdio: 'inherit' })
if (error) throw error
if (status !== 0) process.exit(status ?? 1)
rmSync(STAGE, { recursive: true, force: true })
console.log(PACKAGE)
