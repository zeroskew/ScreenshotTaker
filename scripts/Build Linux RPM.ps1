# Build the Linux version on Windows and pack it as dist\ScreenshotTaker-<version>.x86_64.rpm
# Needs Rust and Python. The other tools go into .tools\ the first time
$OutputEncoding = [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)

$root = Split-Path $PSScriptRoot -Parent
Set-Location $root
$tools = Join-Path $root '.tools'
$zig = Join-Path $tools 'zig\ziglang\zig.exe'
$target = 'x86_64-unknown-linux-gnu'
# Runs with this glibc or newer: Fedora 35, RHEL 9
$glibc = '2.34'

function Stop-Build($text) {
    Write-Host $text -ForegroundColor Red
    exit 1
}

if (-not (Test-Path "$tools\bin\cargo-zigbuild.exe") -or -not (Test-Path "$tools\bin\cargo-generate-rpm.exe")) {
    Write-Host "Installing the build tools into .tools\ (only once)..."
    cargo install --locked --root $tools cargo-zigbuild@0.25.1 cargo-generate-rpm@0.21.1
    if ($LASTEXITCODE -ne 0) { Stop-Build "Could not install the build tools." }
}
if (-not (Test-Path $zig)) {
    Write-Host "Installing the Linux linker into .tools\ (only once)..."
    python -m pip install --quiet --disable-pip-version-check --target "$tools\zig" ziglang==0.15.2
    if ($LASTEXITCODE -ne 0) { Stop-Build "Could not install the Linux linker. Is Python installed?" }
}
rustup target add $target
if ($LASTEXITCODE -ne 0) { Stop-Build "Could not install the Rust files for Linux." }

$env:CARGO_ZIGBUILD_ZIG_PATH = $zig
& "$tools\bin\cargo-zigbuild.exe" zigbuild --release --target "$target.$glibc"
if ($LASTEXITCODE -ne 0) { Stop-Build "Build failed, dist\ is unchanged." }

[void](New-Item -ItemType Directory -Force (Join-Path $root 'dist'))
# Aside first: a failure leaves the last package as it is
$new = Join-Path $root "target\$target\rpm"
if (Test-Path $new) { Remove-Item "$new\*.rpm" }
[void](New-Item -ItemType Directory -Force $new)
& "$tools\bin\cargo-generate-rpm.exe" --target $target --auto-req disabled -o "$new\"
if ($LASTEXITCODE -ne 0) { Stop-Build "Could not make the package, dist\ is unchanged." }

$rpm = Get-Item "$new\*.rpm"
Copy-Item $rpm (Join-Path $root 'dist') -Force -ErrorAction Stop
Write-Host "DONE: dist\$($rpm.Name) ($([math]::Round($rpm.Length / 1MB, 1)) MB)" -ForegroundColor Green
Write-Host "Install it on Linux with: sudo dnf install ./$($rpm.Name)"
exit 0
