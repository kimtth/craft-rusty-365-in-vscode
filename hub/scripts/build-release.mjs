/**
 * Builds the two programs and packs the Windows app into dist/rusty-office-win-x64.zip.
 * Run `npm run build:web` first, in a PowerShell that has loaded `scripts/msvc.ps1`.
 */
import { execFileSync } from 'node:child_process'
import { copyFileSync, cpSync, mkdirSync, rmSync } from 'node:fs'
import { join } from 'node:path'
import { CARGO_HOME, assertNoPrivatePaths, remap, scrubPrivatePaths } from './private-paths.mjs'

const HUB = join(import.meta.dirname, '..')
const DIST = join(HUB, 'dist')
const APP = join(DIST, 'rusty-office')
const ZIP = join(DIST, 'rusty-office-win-x64.zip')

// The programs carry the C runtime, so they start on a PC without the Visual C++ package.
const flags = ['-Ctarget-feature=+crt-static', '-Clink-arg=/PDBALTPATH:%_PDB%', ...remap]
const trim = `/d1trimfile:${CARGO_HOME}\\`
execFileSync('cargo', ['build', '--release', '--locked'], {
  cwd: HUB,
  stdio: 'inherit',
  env: { ...process.env, CARGO_ENCODED_RUSTFLAGS: flags.join('\x1f'), CFLAGS: trim, CXXFLAGS: trim },
})

rmSync(APP, { recursive: true, force: true })
mkdirSync(APP, { recursive: true })
for (const file of ['rusty-office.exe', 'rusty-office-teams.exe']) copyFileSync(join(HUB, 'target', 'release', file), join(APP, file))
for (const file of ['NOTICE.md', 'LICENSE-MIT', 'LICENSE-APACHE']) copyFileSync(join(HUB, '..', file), join(APP, file))
cpSync(join(DIST, 'web'), join(APP, 'web'), { recursive: true })
scrubPrivatePaths(APP)
assertNoPrivatePaths(APP)

rmSync(ZIP, { force: true })
// Windows' own tar writes zip files; the one that comes with Git does not.
execFileSync(join(process.env.SystemRoot, 'System32', 'tar.exe'), ['-a', '-cf', ZIP, '-C', DIST, 'rusty-office'], { stdio: 'inherit' })
console.log(ZIP)
