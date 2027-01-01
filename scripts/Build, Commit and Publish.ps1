# Test and build the Windows exe and the Linux RPM, commit and push all changes, then publish both as a GitHub release
# Raises the last number of the version when the one in Cargo.toml is already published. Asks nothing. Stopped by an error, it
# can just run again. ScreenshotTaker finds its updates in these releases, see src\update.rs
$OutputEncoding = [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$env:GIT_PAGER = 'cat'

$root = Split-Path $PSScriptRoot -Parent
Set-Location $root
$utf8 = [Text.UTF8Encoding]::new($false)

function Stop-Publish($text) {
    Write-Host $text -ForegroundColor Red
    exit 1
}
function Write-Step($text) { Write-Host "`n== $text" -ForegroundColor Yellow }

# Everything which can go wrong early, before the long build
if (-not (Get-Command gh -ErrorAction SilentlyContinue)) { Stop-Publish "The GitHub CLI (gh) is not installed." }
$published = @(gh release list --limit 100 --json tagName --jq '.[].tagName')
if ($LASTEXITCODE -ne 0) { Stop-Publish "Can't read the releases. Log in with: gh auth login" }
$branch = "$(git branch --show-current)"
if ($branch -ne 'main') { Stop-Publish "Releases are made from main, this is '$branch'." }
git fetch --quiet --tags origin
if ($LASTEXITCODE -ne 0) { Stop-Publish "Could not reach the repository." }
if ([int](git rev-list --count 'HEAD..origin/main') -gt 0) { Stop-Publish "GitHub has newer commits, pull them first." }

$cargo = Join-Path $root 'Cargo.toml'
$text = [IO.File]::ReadAllText($cargo)
$pattern = [regex]'(?m)^version = "(\d+)\.(\d+)\.(\d+)"'
$found = $pattern.Match($text)
if (-not $found.Success) { Stop-Publish "No version like 1.2.3 in Cargo.toml." }
$major, $minor, $patch = $found.Groups[1..3] | ForEach-Object { [int]$_.Value }
$last = "v$major.$minor.$patch"
if ($published -contains $last) {
    if (-not (git status --porcelain) -and "$(git rev-parse "$last^{commit}")" -eq "$(git rev-parse HEAD)") {
        Write-Host "$last is published and nothing changed since."
        exit 0
    }
    while ($published -contains "v$major.$minor.$patch") { $patch++ }
    [IO.File]::WriteAllText($cargo, $pattern.Replace($text, "version = `"$major.$minor.$patch`"", 1), $utf8)
}
$version = "$major.$minor.$patch"
Write-Host "Version $version" -ForegroundColor Green

Write-Step "Test"
cargo test
if ($LASTEXITCODE -ne 0) { Stop-Publish "Tests failed, nothing was committed or published." }

Write-Step "Build for Windows"
cargo build --release
if ($LASTEXITCODE -ne 0) { Stop-Publish "Build failed, nothing was committed or published." }
$exe = Join-Path $root 'target\release\ScreenshotTaker.exe'

Write-Step "Build for Linux"
& (Join-Path $PSScriptRoot 'Build Linux RPM.ps1')
if ($LASTEXITCODE -ne 0) { Stop-Publish "Nothing was committed or published." }
$rpm = Join-Path $root "dist\ScreenshotTaker-$version-1.x86_64.rpm"
foreach ($file in $exe, $rpm) {
    if (-not (Test-Path $file)) { Stop-Publish "$file is missing, nothing was committed or published." }
}

Write-Step "Commit and push"
git -c core.safecrlf=false add -A
if ($LASTEXITCODE -ne 0) { Stop-Publish "Could not add the changes." }
if (git status --porcelain) {
    git diff --cached --stat
    # The model picked for this script in AI Terminal > Options > Scripts, else Claude Haiku
    $model = if ($env:AI_TERMINAL_MODEL -and $env:AI_TERMINAL_CLI -in $null, '', 'claude') { $env:AI_TERMINAL_MODEL } else { 'haiku' }
    $system = "You describe the changes of a new version of Screenshot Taker, a screenshot tool, for its users and the git history. Output only a few short bullet points starting with '- '. No headline, no code fences, no preamble. Don't mention the version number."
    $diff = (git diff --cached -- . ':!Cargo.lock' | Select-Object -First 1500) -join "`n"
    Write-Host "Writing the message ($model)..." -ForegroundColor DarkGray
    $changes = $null
    if (Get-Command claude -ErrorAction SilentlyContinue) {
        $changes = $diff | claude -p --model $model --tools '""' --strict-mcp-config --no-session-persistence --system-prompt $system "Describe the changes in this diff."
        if ($LASTEXITCODE -ne 0) { $changes = $null }
    }
    if (-not $changes) { Write-Host "No message from claude, using a plain one." -ForegroundColor Yellow }
    $message = (@("Screenshot Taker $version", '') + $changes) -join "`n"
    Write-Host $message -ForegroundColor Cyan
    $message | git commit --quiet -F -
    if ($LASTEXITCODE -ne 0) { Stop-Publish "Could not commit." }
} else {
    Write-Host "Nothing to commit."
}
git push origin main
if ($LASTEXITCODE -ne 0) { Stop-Publish "Could not push, nothing was published. Run this script again." }

Write-Step "Publish"
# What the commits since the last release say
$range = if (git tag --list $last) { "$last..HEAD" } else { 'HEAD~1..HEAD' }
$log = (git log $range --reverse --format='%b') -join "`n"
$notes = @"
$($log.Trim())

## Download

- **Windows:** ``ScreenshotTaker.exe``. No installation, just start it. It isn't signed, so Windows may show a warning the first time.
- **Fedora and other Linux with RPM (x86_64, glibc 2.34 or newer):** ``sudo dnf install ./ScreenshotTaker-$version-1.x86_64.rpm``. The package isn't signed.

Since version 0.1.5 Screenshot Taker looks for updates itself.
"@
$file = Join-Path $env:TEMP "ScreenshotTaker-notes-$PID.md"
[IO.File]::WriteAllText($file, $notes.Trim(), $utf8)
gh release create "v$version" $exe $rpm --target "$(git rev-parse HEAD)" --title "Screenshot Taker $version" --notes-file $file
$code = $LASTEXITCODE
Remove-Item $file -ErrorAction SilentlyContinue
if ($code -ne 0) { Stop-Publish "Could not publish. The changes are pushed, run this script again." }
git fetch --quiet --tags origin
Write-Host "DONE: https://github.com/zeroskew/ScreenshotTaker/releases/tag/v$version" -ForegroundColor Green
exit 0
