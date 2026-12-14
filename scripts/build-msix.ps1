param(
  [switch]$SkipBuild,
  [string]$OutDir = "target/release/bundle/msix"
)

$ErrorActionPreference = "Stop"

$repoRoot = Split-Path -Parent $PSScriptRoot
Push-Location $repoRoot

try {
  $conf = Get-Content -Raw "src-tauri/tauri.conf.json" | ConvertFrom-Json
  $version = "$($conf.version)".Trim()
  if ($version -notmatch '^\d+\.\d+\.\d+$') {
    throw "Unsupported version format '$version'. Expected Major.Minor.Patch (e.g. 0.1.0)."
  }

  $exePath = Join-Path $repoRoot "target\release\daynote-desktop.exe"
  if (-not $SkipBuild -or -not (Test-Path $exePath)) {
    Write-Host "[MSIX] Building frontend..."
    pnpm build
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    Write-Host "[MSIX] Building daynote-desktop (release)..."
    cargo build --release -p daynote-desktop
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
  }

  if (-not (Test-Path $exePath)) {
    throw "Release binary not found at $exePath"
  }

  $makeappx = Get-ChildItem "C:\Program Files (x86)\Windows Kits\10\bin" -Recurse -Filter "makeappx.exe" -ErrorAction SilentlyContinue |
    Where-Object { $_.FullName -match '\\x64\\makeappx\.exe$' } |
    Sort-Object FullName -Descending |
    Select-Object -First 1

  if (-not $makeappx) {
    throw "makeappx.exe (Windows 10/11 SDK) not found."
  }

  $stageDir = Join-Path $repoRoot "target\msix-stage"
  Remove-Item -Recurse -Force $stageDir -ErrorAction SilentlyContinue
  New-Item -ItemType Directory -Force -Path (Join-Path $stageDir "Assets") | Out-Null

  Copy-Item $exePath -Destination (Join-Path $stageDir "daynote-desktop.exe") -Force
  Copy-Item (Join-Path $repoRoot "packaging\msix\Assets\*") -Destination (Join-Path $stageDir "Assets") -Force

  $manifestTemplate = [System.IO.File]::ReadAllText(
    (Join-Path $repoRoot "packaging\msix\AppxManifest.xml"),
    [System.Text.Encoding]::UTF8
  )
  $manifestContent = $manifestTemplate.Replace("{{VERSION}}", $version)
  [System.IO.File]::WriteAllText(
    (Join-Path $stageDir "AppxManifest.xml"),
    $manifestContent,
    (New-Object System.Text.UTF8Encoding($false))
  )

  $resolvedOutDir = if ([System.IO.Path]::IsPathRooted($OutDir)) { $OutDir } else { Join-Path $repoRoot $OutDir }
  New-Item -ItemType Directory -Force -Path $resolvedOutDir | Out-Null

  $msixPath = Join-Path $resolvedOutDir "DayNote_${version}_x64.msix"
  Write-Host "[MSIX] Packing $msixPath using $($makeappx.FullName)..."
  & $makeappx.FullName pack /d $stageDir /p $msixPath /o
  if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

  $sizeMB = [Math]::Round((Get-Item $msixPath).Length / 1MB, 2)
  Write-Host "[MSIX] Success: $msixPath ($sizeMB MB)"
} finally {
  Pop-Location
}
