# Build the release exe into dist\, stop the running ScreenshotTaker and start the new one
$OutputEncoding = [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)

$root = Split-Path $PSScriptRoot -Parent
Set-Location $root
$built = Join-Path $root 'target\release\ScreenshotTaker.exe'
$exe = Join-Path $root 'dist\ScreenshotTaker.exe'

function Stop-ScreenshotTaker($processes) {
    foreach ($p in $processes) {
        Write-Host "Stopping ScreenshotTaker ($($p.Id))"
        Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
        # The exe stays locked until the process is really gone
        [void]$p.WaitForExit(5000)
    }
}

# Only an instance started from target\ blocks the build. Others keep running in case the build fails
Stop-ScreenshotTaker @(Get-Process ScreenshotTaker -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $built })

cargo build --release
if ($LASTEXITCODE -ne 0) {
    Write-Host "Build failed, dist\ is unchanged." -ForegroundColor Red
    exit 1
}

# The tray icon, and any open capture, editor or settings window
Stop-ScreenshotTaker @(Get-Process ScreenshotTaker -ErrorAction SilentlyContinue)

try {
    [void](New-Item -ItemType Directory -Force (Join-Path $root 'dist') -ErrorAction Stop)
    Copy-Item $built $exe -Force -ErrorAction Stop
} catch {
    Write-Host "Could not copy into dist\: $_" -ForegroundColor Red
    exit 1
}

$app = Start-Process $exe -WorkingDirectory (Split-Path $exe) -PassThru
if ($app.WaitForExit(1000)) {
    Write-Host "ScreenshotTaker ended right away, exit code $($app.ExitCode)." -ForegroundColor Red
    exit 1
}
Write-Host "DONE, ScreenshotTaker is running ($($app.Id))" -ForegroundColor Green
exit 0
