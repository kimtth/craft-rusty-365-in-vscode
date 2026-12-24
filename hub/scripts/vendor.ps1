# Copies the parts of the reference projects that Rusty Office builds on into hub/vendor.
# Run it only to update them: needs the projects as git checkouts in refs/.
$ErrorActionPreference = 'Stop'
$hub = Split-Path $PSScriptRoot
$refs = Join-Path (Split-Path $hub) 'refs'
$vendor = Join-Path $hub 'vendor'

$craft = 'Cargo.toml', 'Cargo.lock', '.cargo', 'apps', 'crates', 'assets', 'xtask', 'vendor', 'licenses', 'LICENSE-*', 'NOTICE', 'ATTRIBUTION*'
$parts = [ordered]@{
    wordcraft     = $craft
    gridcraft     = $craft
    deckcraft     = $craft
    pdfcraft      = $craft + 'docs/brand'
    'rusty-teams' = @('Cargo.toml', 'LICENSE', 'crates/app/assets/emoticons.tsv', 'crates/app/assets/symbols') + ('core', 'store', 'graph', 'chatsvc', 'session', 'webview' | ForEach-Object { "crates/$_" })
    ieumoffice    = 'LICENSE', 'NOTICE', 'packages/whiteboard-engine/rust', 'vendor/rhwp-core', 'vendor/drawio', 'apps/shell/build/shell-new', 'apps/shell/src/renderer/src/assets'
}

$sources = foreach ($name in $parts.Keys) {
    $source = Join-Path $refs $name
    $target = Join-Path $vendor $name
    if (Test-Path $target) { Remove-Item $target -Recurse -Force }
    New-Item -ItemType Directory -Force $target | Out-Null
    $tracked = git -C $source ls-files -- $parts[$name]
    $archive = Join-Path ([IO.Path]::GetTempPath()) "rusty-office-$name.zip"
    $paths = $parts[$name] | Where-Object { $pattern = $_; $tracked | Where-Object { $_ -like $pattern -or $_ -like "$pattern/*" } | Select-Object -First 1 }
    git -C $source archive --format=zip -o $archive HEAD -- $paths
    if ($LASTEXITCODE) { throw "git archive failed for $name" }
    Expand-Archive $archive $target -Force
    Remove-Item $archive
    [ordered]@{ name = $name; url = (git -C $source remote get-url origin); commit = (git -C $source rev-parse HEAD) }
}

# Only the Teams data crates are copied, so the desktop client's patches do not apply.
$manifest = Join-Path $vendor 'rusty-teams/Cargo.toml'
$text = [IO.File]::ReadAllText($manifest)
[IO.File]::WriteAllText($manifest, $text.Substring(0, $text.IndexOf('[patch.crates-io]')).TrimEnd() + "`n")

function Edit-Vendored($file, $old, $new) {
    $path = Join-Path $vendor $file
    $text = [IO.File]::ReadAllText($path)
    # Git may give this script and the copied file different line endings.
    $eol = if ($text.Contains("`r`n")) { "`r`n" } else { "`n" }
    $old = $old -replace '\r?\n', $eol
    $new = $new -replace '\r?\n', $eol
    if (-not $text.Contains($old)) { throw "$file changed: review the edit in vendor.ps1" }
    [IO.File]::WriteAllText($path, $text.Replace($old, $new))
}

# DeckCraft has Japanese in its catalogs but does not offer it yet. Rusty Office adds Korean in i18n/.
Edit-Vendored 'deckcraft/crates/ui-egui/src/i18n.rs' '[&str; 4] = ["en", "de", "fr", "es"]' '[&str; 6] = ["en", "de", "fr", "es", "ko", "ja"]'

# GridCraft's web build keeps to English for Japanese and Korean readers, in case the fonts are missing. Here they are not.
Edit-Vendored 'gridcraft/apps/gridcraft-web/src/web.rs' @'
                    if !matches!(
                        browser,
                        gridcraft_ui_egui::i18n::Language::Zh | gridcraft_ui_egui::i18n::Language::Ja | gridcraft_ui_egui::i18n::Language::Ko
                    ) {
'@ '                    if browser != gridcraft_ui_egui::i18n::Language::Zh {'

node (Join-Path $PSScriptRoot 'vendor-fonts.mjs')
if ($LASTEXITCODE) { throw 'vendor-fonts.mjs failed' }

$sources | ConvertTo-Json | Set-Content (Join-Path $vendor 'sources.json')
