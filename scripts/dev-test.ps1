<#
.SYNOPSIS
  Interactive local development & Staging Test Lab helper for DayNote Desktop.

.DESCRIPTION
  Wraps common DayNote testing workflows into a safe interactive menu (or -Action CLI):
  - Start isolated dev mode (`pnpm tauri dev`, data under `.daynote-dev\`)
  - Clean `.daynote-dev\` and start fresh
  - Open Staging Test Lab visual console (`/__test-lab`)
  - Inspect `/v1/flags` evaluation results (with optional desktopVersion)
  - Inspect `/v1/test-lab/session` gateway mode status
  - Create / reset / wipe Staging test data via `/v1/test-lab/*` (requires TEST_LAB_SECRET,
    sent via the `X-Test-Lab-Secret` header so cookie-authenticated CSRF checks do not block CLI calls)
  - Initialize ignored local `.env.dev` pointing to Staging

  Safety guard: refuses to invoke `/v1/test-lab/*` against Production origins.

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File scripts/dev-test.ps1
  powershell -ExecutionPolicy Bypass -File scripts/dev-test.ps1 -Action Flags
  powershell -ExecutionPolicy Bypass -File scripts/dev-test.ps1 -Action OpenLab
#>

[CmdletBinding()]
param(
  [ValidateSet("Menu", "Start", "CleanStart", "OpenLab", "Flags", "Session", "InitEnv", "Help")]
  [string]$Action = "Menu",

  [string]$CloudUrl = "",
  [string]$DesktopVersion = "",
  [string]$Secret = ""
)

$ErrorActionPreference = "Stop"

$RepoRoot = Split-Path -Parent $PSScriptRoot
$EnvDevPath = Join-Path $RepoRoot ".env.dev"
$DevDataDir = Join-Path $RepoRoot ".daynote-dev"
$DefaultStagingCn = "https://note-test.daybreaker.cn"
$DefaultStagingGlobal = "https://note-global-test.daybreaker.cn"

function Read-DotEnvFile {
  param([string]$Path)
  $map = @{}
  if (-not (Test-Path $Path)) { return $map }
  foreach ($rawLine in Get-Content -Path $Path -Encoding UTF8) {
    $line = $rawLine.Trim()
    if (-not $line -or $line.StartsWith("#")) { continue }
    $idx = $line.IndexOf("=")
    if ($idx -lt 1) { continue }
    $key = $line.Substring(0, $idx).Trim()
    $val = $line.Substring($idx + 1).Trim()
    if (($val.StartsWith('"') -and $val.EndsWith('"')) -or ($val.StartsWith("'") -and $val.EndsWith("'"))) {
      $val = $val.Substring(1, $val.Length - 2)
    }
    $map[$key] = $val
  }
  return $map
}

function Load-DevEnv {
  $vars = Read-DotEnvFile -Path $EnvDevPath
  foreach ($k in $vars.Keys) {
    if (-not (Test-Path "Env:$k")) {
      Set-Item -Path "Env:$k" -Value $vars[$k]
    }
  }
  return $vars
}

function Resolve-StagingOrigin {
  param([hashtable]$EnvMap)
  if ($CloudUrl.Trim()) {
    return $CloudUrl.Trim().TrimEnd("/")
  }
  foreach ($candidate in @($env:DAYNOTE_CLOUD_URL, $EnvMap["DAYNOTE_CLOUD_URL"], $env:DAYNOTE_CLOUD_CN_URL, $EnvMap["DAYNOTE_CLOUD_CN_URL"])) {
    if ($candidate -and $candidate.Trim()) {
      return $candidate.Trim().TrimEnd("/")
    }
  }
  return $DefaultStagingCn
}

function Assert-NotProductionOrigin {
  param([string]$Origin)
  $uri = [Uri]$Origin
  $hostName = $uri.Host.TrimEnd('.').ToLowerInvariant()
  if ($hostName -eq "note.daybreaker.cn" -or $hostName -eq "note-global.daybreaker.cn") {
    throw "[Safety Block] Refusing to run Test Lab action against Production host '$hostName'. Set DAYNOTE_CLOUD_CN_URL=$DefaultStagingCn in .env.dev or pass -CloudUrl."
  }
}

function Resolve-AppVersion {
  if ($DesktopVersion.Trim()) { return $DesktopVersion.Trim() }
  $pkgPath = Join-Path $RepoRoot "package.json"
  if (Test-Path $pkgPath) {
    $pkg = Get-Content -Path $pkgPath -Raw -Encoding UTF8 | ConvertFrom-Json
    if ($pkg.version) { return [string]$pkg.version }
  }
  return "0.1.4"
}

function Resolve-TestLabSecret {
  param([hashtable]$EnvMap, [switch]$Prompt)
  $resolvedSecret = $Secret
  if (-not $resolvedSecret) { $resolvedSecret = $env:TEST_LAB_SECRET }
  if (-not $resolvedSecret) { $resolvedSecret = $EnvMap["TEST_LAB_SECRET"] }
  if (-not $resolvedSecret -and $Prompt) {
    $secure = Read-Host "Enter TEST_LAB_SECRET" -AsSecureString
    $ptr = [Runtime.InteropServices.Marshal]::SecureStringToBSTR($secure)
    try {
      $resolvedSecret = [Runtime.InteropServices.Marshal]::PtrToStringAuto($ptr)
    } finally {
      [Runtime.InteropServices.Marshal]::ZeroFreeBSTR($ptr)
    }
  }
  return $resolvedSecret
}

function Get-TestLabAuthHeaders {
  param([string]$Origin, [hashtable]$EnvMap)
  Assert-NotProductionOrigin -Origin $Origin

  $resolvedSecret = Resolve-TestLabSecret -EnvMap $EnvMap -Prompt
  if (-not $resolvedSecret) {
    throw "TEST_LAB_SECRET is required."
  }

  # Validate the secret and read gateway info via the session endpoint.
  $body = @{ secret = $resolvedSecret } | ConvertTo-Json -Compress
  $resp = Invoke-RestMethod -Method Post -Uri "$Origin/v1/test-lab/session" `
    -ContentType "application/json" -Body $body
  Write-Host "[OK] Authenticated to Test Lab ($Origin) - appEnv=$($resp.appEnv), alipayNowPayMode=$($resp.alipayNowPayMode)" -ForegroundColor Green

  # Use header auth (X-Test-Lab-Secret) for API calls: the server only runs its
  # Origin/Sec-Fetch-Site CSRF check for cookie-authenticated requests, and a
  # PowerShell CLI client does not send browser Origin headers.
  return @{ "X-Test-Lab-Secret" = $resolvedSecret }
}

function Invoke-StartDev {
  param([bool]$CleanFirst = $false)
  Push-Location $RepoRoot
  try {
    $null = Load-DevEnv
    if ($CleanFirst -and (Test-Path $DevDataDir)) {
      Write-Host "[DayNote] Removing isolated dev data: $DevDataDir" -ForegroundColor Yellow
      Remove-Item -Recurse -Force $DevDataDir
    }
    Write-Host "[DayNote] Starting isolated dev mode (pnpm tauri dev)..." -ForegroundColor Cyan
    if ($env:DAYNOTE_CLOUD_URL) { Write-Host "  DAYNOTE_CLOUD_URL=$env:DAYNOTE_CLOUD_URL" }
    if ($env:DAYNOTE_CLOUD_CN_URL) { Write-Host "  DAYNOTE_CLOUD_CN_URL=$env:DAYNOTE_CLOUD_CN_URL" }
    if ($env:DAYNOTE_CLOUD_GLOBAL_URL) { Write-Host "  DAYNOTE_CLOUD_GLOBAL_URL=$env:DAYNOTE_CLOUD_GLOBAL_URL" }
    & pnpm tauri dev
  } finally {
    Pop-Location
  }
}

function Invoke-OpenLab {
  param([string]$Origin)
  Assert-NotProductionOrigin -Origin $Origin
  $url = "$Origin/__test-lab"
  Write-Host "[DayNote] Opening $url" -ForegroundColor Cyan
  Start-Process $url
}

function Invoke-CheckFlags {
  param([string]$Origin)
  $ver = Resolve-AppVersion
  $headers = @{ "X-DayNote-Desktop-Version" = $ver }
  Write-Host "[DayNote] GET $Origin/v1/flags (X-DayNote-Desktop-Version: $ver)" -ForegroundColor Cyan
  $resp = Invoke-RestMethod -Method Get -Uri "$Origin/v1/flags" -Headers $headers
  $resp | ConvertTo-Json -Depth 6
}

function Invoke-CheckSession {
  param([string]$Origin, [hashtable]$EnvMap)
  Assert-NotProductionOrigin -Origin $Origin
  Write-Host "[DayNote] GET $Origin/v1/test-lab/session" -ForegroundColor Cyan
  $headers = @{}
  $resolvedSecret = Resolve-TestLabSecret -EnvMap $EnvMap
  if ($resolvedSecret) { $headers["X-Test-Lab-Secret"] = $resolvedSecret }
  $resp = Invoke-RestMethod -Method Get -Uri "$Origin/v1/test-lab/session" -Headers $headers
  $resp | ConvertTo-Json -Depth 6
}

function Invoke-InitEnvDev {
  $existing = Read-DotEnvFile -Path $EnvDevPath
  $existingSecret = if ($existing.ContainsKey("TEST_LAB_SECRET")) { $existing["TEST_LAB_SECRET"] } else { "" }
  $lines = @(
    "# Local ignored dev/test environment overrides for DayNote Desktop (start.cmd / scripts/dev-test.ps1)",
    "DAYNOTE_CLOUD_CN_URL=$DefaultStagingCn",
    "DAYNOTE_CLOUD_GLOBAL_URL=$DefaultStagingGlobal"
  )
  if ($existingSecret) {
    $lines += "TEST_LAB_SECRET=$existingSecret"
  } else {
    $lines += "# TEST_LAB_SECRET=<paste from /opt/daynote-cloud-staging/.env>"
  }
  # Write UTF-8 without BOM so Windows `start.cmd` / `for /f` can parse the first line cleanly.
  $utf8NoBom = New-Object System.Text.UTF8Encoding($false)
  [System.IO.File]::WriteAllText($EnvDevPath, (($lines -join "`r`n") + "`r`n"), $utf8NoBom)
  Write-Host "[OK] Wrote $EnvDevPath (git-ignored)." -ForegroundColor Green
}

function Invoke-SeedMockAccount {
  param([string]$Origin, [hashtable]$EnvMap)
  $headers = Get-TestLabAuthHeaders -Origin $Origin -EnvMap $EnvMap
  $defaultEmail = "mock-$(Get-Date -Format 'yyyyMMdd-HHmmss')@test.daybreaker.cn"
  $email = Read-Host "Mock account email [default: $defaultEmail]"
  if (-not $email.Trim()) { $email = $defaultEmail }
  $preset = Read-Host "Preset (fresh|trial|pro_monthly|pro_yearly|expiring_soon|expired|past_due|deletion_pending) [default: trial]"
  if (-not $preset.Trim()) { $preset = "trial" }
  $payload = @{
    email = $email.Trim()
    preset = $preset.Trim()
  }
  $body = $payload | ConvertTo-Json -Compress
  $resp = Invoke-RestMethod -Method Post -Uri "$Origin/v1/test-lab/accounts" `
    -ContentType "application/json" -Body $body -Headers $headers
  $resp | ConvertTo-Json -Depth 6
}

function Invoke-ResetSingleAccount {
  param([string]$Origin, [hashtable]$EnvMap)
  $headers = Get-TestLabAuthHeaders -Origin $Origin -EnvMap $EnvMap
  $userId = Read-Host "Target userId to reset (check /__test-lab for IDs)"
  if (-not $userId.Trim()) {
    Write-Host "[Cancelled] Empty userId." -ForegroundColor Yellow
    return
  }
  $mode = Read-Host "Reset mode (data_only|hard_delete) [default: data_only]"
  if (-not $mode.Trim()) { $mode = "data_only" }
  $confirm = Read-Host "Type YES to reset ($mode) userId '$($userId.Trim())' on $Origin"
  if ($confirm -cne "YES") {
    Write-Host "[Cancelled]" -ForegroundColor Yellow
    return
  }
  $body = @{ mode = $mode.Trim(); clearTrialHistory = $true } | ConvertTo-Json -Compress
  $resp = Invoke-RestMethod -Method Post -Uri "$Origin/v1/test-lab/accounts/$($userId.Trim())/reset" `
    -ContentType "application/json" -Body $body -Headers $headers
  $resp | ConvertTo-Json -Depth 6
}

function Invoke-WipeDatabase {
  param([string]$Origin, [hashtable]$EnvMap)
  $headers = Get-TestLabAuthHeaders -Origin $Origin -EnvMap $EnvMap
  Write-Host "[WARNING] This will wipe ALL accounts and data on $Origin!" -ForegroundColor Red
  $phrase = Read-Host "Type WIPE_STAGING_DB to confirm"
  if ($phrase -cne "WIPE_STAGING_DB") {
    Write-Host "[Cancelled]" -ForegroundColor Yellow
    return
  }
  $body = @{ confirm = "WIPE_STAGING_DB"; keepFeatureFlags = $true; seedStandardAccounts = $false } | ConvertTo-Json -Compress
  $resp = Invoke-RestMethod -Method Post -Uri "$Origin/v1/test-lab/wipe" `
    -ContentType "application/json" -Body $body -Headers $headers
  $resp | ConvertTo-Json -Depth 6
}

$envMap = Load-DevEnv
$origin = Resolve-StagingOrigin -EnvMap $envMap

switch ($Action) {
  "Start"      { Invoke-StartDev -CleanFirst $false; return }
  "CleanStart" { Invoke-StartDev -CleanFirst $true; return }
  "OpenLab"    { Invoke-OpenLab -Origin $origin; return }
  "Flags"      { Invoke-CheckFlags -Origin $origin; return }
  "Session"    { Invoke-CheckSession -Origin $origin -EnvMap $envMap; return }
  "InitEnv"    { Invoke-InitEnvDev; return }
  "Help"       { Get-Help $PSCommandPath -Detailed; return }
}

while ($true) {
  Write-Host ""
  Write-Host "=== DayNote Dev & Test Lab Helper ===" -ForegroundColor Cyan
  Write-Host "Origin: $origin  |  .env.dev: $(if (Test-Path $EnvDevPath) { 'found' } else { 'missing' })"
  Write-Host "  1) Start isolated dev mode (pnpm tauri dev)"
  Write-Host "  2) Clean .daynote-dev\ and start fresh"
  Write-Host "  3) Open Staging Test Lab in browser (/__test-lab)"
  Write-Host "  4) Check /v1/flags evaluation"
  Write-Host "  5) Check /v1/test-lab/session & payment mode"
  Write-Host "  6) Seed mock test account (requires TEST_LAB_SECRET)"
  Write-Host "  7) Reset single test account (requires TEST_LAB_SECRET)"
  Write-Host "  8) Wipe Staging database (WIPE_STAGING_DB confirmation)"
  Write-Host "  9) Write/refresh local .env.dev pointing to Staging"
  Write-Host "  0) Exit"
  $choice = Read-Host "Select an option"

  try {
    switch ($choice) {
      "1" { Invoke-StartDev -CleanFirst $false }
      "2" { Invoke-StartDev -CleanFirst $true }
      "3" { Invoke-OpenLab -Origin $origin }
      "4" { Invoke-CheckFlags -Origin $origin }
      "5" { Invoke-CheckSession -Origin $origin -EnvMap $envMap }
      "6" { Invoke-SeedMockAccount -Origin $origin -EnvMap $envMap }
      "7" { Invoke-ResetSingleAccount -Origin $origin -EnvMap $envMap }
      "8" { Invoke-WipeDatabase -Origin $origin -EnvMap $envMap }
      "9" { Invoke-InitEnvDev; $envMap = Load-DevEnv; $origin = Resolve-StagingOrigin -EnvMap $envMap }
      "0" { return }
      default { Write-Host "Invalid choice." -ForegroundColor Yellow }
    }
  } catch {
    Write-Host "[ERROR] $($_.Exception.Message)" -ForegroundColor Red
  }
}
