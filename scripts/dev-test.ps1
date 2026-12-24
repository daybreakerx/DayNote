<#
.SYNOPSIS
  DayNote 桌面端本地联调与 Staging Test Lab 交互式辅助脚本。

.DESCRIPTION
  将常用测试流程封装为安全的交互式菜单（也支持 -Action 命令行参数）：
  - 启动隔离测试模式（pnpm tauri dev，数据独立存放在 .daynote-dev\）
  - 清空 .daynote-dev\ 并重新启动
  - 在浏览器打开 Staging Test Lab 可视化控制台（/__test-lab）
  - 检查 /v1/flags 功能开关评估结果（支持指定 desktopVersion）
  - 检查 /v1/test-lab/session 会话与支付网关模式
  - 通过 /v1/test-lab/* 快速创建 / 重置 Mock 测试账号或清空 Staging 测试库（需 TEST_LAB_SECRET）
  - 初始化本地忽略的 .env.dev 测试环境配置

  安全保护：严禁对生产环境域名调用 /v1/test-lab/*。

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
  $hostName = $uri.Host.ToLowerInvariant()
  if ($hostName -eq "note.daybreaker.cn" -or $hostName -eq "note-global.daybreaker.cn") {
    throw "[安全拦截] 禁止对生产环境域名 '$hostName' 执行 Test Lab 操作。请在 .env.dev 中设置 DAYNOTE_CLOUD_CN_URL=$DefaultStagingCn 或传入 -CloudUrl。"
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

function Get-TestLabSession {
  param([string]$Origin, [hashtable]$EnvMap)
  Assert-NotProductionOrigin -Origin $Origin

  $resolvedSecret = $Secret
  if (-not $resolvedSecret) { $resolvedSecret = $env:TEST_LAB_SECRET }
  if (-not $resolvedSecret) { $resolvedSecret = $EnvMap["TEST_LAB_SECRET"] }
  if (-not $resolvedSecret) {
    $secure = Read-Host "请输入 $Origin 的 TEST_LAB_SECRET 密钥" -AsSecureString
    $ptr = [Runtime.InteropServices.Marshal]::SecureStringToBSTR($secure)
    try {
      $resolvedSecret = [Runtime.InteropServices.Marshal]::PtrToStringAuto($ptr)
    } finally {
      [Runtime.InteropServices.Marshal]::ZeroFreeBSTR($ptr)
    }
  }
  if (-not $resolvedSecret) {
    throw "必须提供 TEST_LAB_SECRET 密钥。"
  }

  $session = New-Object Microsoft.PowerShell.Commands.WebRequestSession
  $body = @{ secret = $resolvedSecret } | ConvertTo-Json -Compress
  $resp = Invoke-RestMethod -Method Post -Uri "$Origin/v1/test-lab/session" `
    -ContentType "application/json" -Body $body -WebSession $session
  Write-Host "[成功] 已登录 Test Lab ($Origin) - 环境=$($resp.appEnv), 支付宝模式=$($resp.alipayNowPayMode)" -ForegroundColor Green
  return $session
}

function Invoke-StartDev {
  param([bool]$CleanFirst = $false)
  Push-Location $RepoRoot
  try {
    $null = Load-DevEnv
    if ($CleanFirst -and (Test-Path $DevDataDir)) {
      Write-Host "[DayNote] 正在清空本地隔离测试数据: $DevDataDir" -ForegroundColor Yellow
      Remove-Item -Recurse -Force $DevDataDir
    }
    Write-Host "[DayNote] 正在启动隔离测试模式 (pnpm tauri dev)..." -ForegroundColor Cyan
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
  Write-Host "[DayNote] 正在打开控制台: $url" -ForegroundColor Cyan
  Start-Process $url
}

function Invoke-CheckFlags {
  param([string]$Origin)
  $ver = Resolve-AppVersion
  $headers = @{ "X-DayNote-Desktop-Version" = $ver }
  Write-Host "[DayNote] 请求 GET $Origin/v1/flags (X-DayNote-Desktop-Version: $ver)" -ForegroundColor Cyan
  $resp = Invoke-RestMethod -Method Get -Uri "$Origin/v1/flags" -Headers $headers
  $resp | ConvertTo-Json -Depth 6
}

function Invoke-CheckSession {
  param([string]$Origin)
  Assert-NotProductionOrigin -Origin $Origin
  Write-Host "[DayNote] 请求 GET $Origin/v1/test-lab/session" -ForegroundColor Cyan
  $resp = Invoke-RestMethod -Method Get -Uri "$Origin/v1/test-lab/session"
  $resp | ConvertTo-Json -Depth 6
}

function Invoke-InitEnvDev {
  $existing = Read-DotEnvFile -Path $EnvDevPath
  $existingSecret = if ($existing.ContainsKey("TEST_LAB_SECRET")) { $existing["TEST_LAB_SECRET"] } else { "" }
  $lines = @(
    "# DayNote 桌面端本地隔离测试环境覆盖配置（已被 .gitignore 忽略，供 start.cmd / scripts/dev-test.ps1 读取）",
    "DAYNOTE_CLOUD_CN_URL=$DefaultStagingCn",
    "DAYNOTE_CLOUD_GLOBAL_URL=$DefaultStagingGlobal"
  )
  if ($existingSecret) {
    $lines += "TEST_LAB_SECRET=$existingSecret"
  } else {
    $lines += "# TEST_LAB_SECRET=<从服务器 /opt/daynote-cloud-staging/.env 中复制>"
  }
  Set-Content -Path $EnvDevPath -Value ($lines -join "`n") -Encoding UTF8
  Write-Host "[成功] 已写入 $EnvDevPath（已被 Git 忽略）。" -ForegroundColor Green
}

function Invoke-SeedMockAccount {
  param([string]$Origin, [hashtable]$EnvMap)
  $session = Get-TestLabSession -Origin $Origin -EnvMap $EnvMap
  $defaultEmail = "mock-$(Get-Date -Format 'yyyyMMdd-HHmmss')@test.daybreaker.cn"
  $email = Read-Host "Mock 账号邮箱 [默认: $defaultEmail]"
  if (-not $email.Trim()) { $email = $defaultEmail }
  $preset = Read-Host "账号预设 (fresh|trial|pro_monthly|pro_yearly|expiring_soon|expired|past_due|deletion_pending) [默认: trial]"
  if (-not $preset.Trim()) { $preset = "trial" }
  $payload = @{
    email = $email.Trim()
    preset = $preset.Trim()
  }
  $body = $payload | ConvertTo-Json -Compress
  $resp = Invoke-RestMethod -Method Post -Uri "$Origin/v1/test-lab/accounts" `
    -ContentType "application/json" -Body $body -WebSession $session
  $resp | ConvertTo-Json -Depth 6
}

function Invoke-ResetSingleAccount {
  param([string]$Origin, [hashtable]$EnvMap)
  $session = Get-TestLabSession -Origin $Origin -EnvMap $EnvMap
  $userId = Read-Host "请输入要重置的 userId（可在 /__test-lab 页面查看）"
  if (-not $userId.Trim()) {
    Write-Host "[已取消] userId 不能为空。" -ForegroundColor Yellow
    return
  }
  $mode = Read-Host "重置模式 (data_only=仅清数据 | hard_delete=彻底删除账号) [默认: data_only]"
  if (-not $mode.Trim()) { $mode = "data_only" }
  $confirm = Read-Host "请输入 YES 确认对 $Origin 上的 userId '$($userId.Trim())' 执行重置 ($mode)"
  if ($confirm -cne "YES") {
    Write-Host "[已取消]" -ForegroundColor Yellow
    return
  }
  $body = @{ mode = $mode.Trim(); clearTrialHistory = $true } | ConvertTo-Json -Compress
  $resp = Invoke-RestMethod -Method Post -Uri "$Origin/v1/test-lab/accounts/$($userId.Trim())/reset" `
    -ContentType "application/json" -Body $body -WebSession $session
  $resp | ConvertTo-Json -Depth 6
}

function Invoke-WipeDatabase {
  param([string]$Origin, [hashtable]$EnvMap)
  $session = Get-TestLabSession -Origin $Origin -EnvMap $EnvMap
  Write-Host "[警告] 此操作将清空 $Origin 上的所有账号与业务数据！" -ForegroundColor Red
  $phrase = Read-Host "请输入 WIPE_STAGING_DB 确认清空"
  if ($phrase -cne "WIPE_STAGING_DB") {
    Write-Host "[已取消]" -ForegroundColor Yellow
    return
  }
  $body = @{ confirm = "WIPE_STAGING_DB"; keepFeatureFlags = $true; seedStandardAccounts = $false } | ConvertTo-Json -Compress
  $resp = Invoke-RestMethod -Method Post -Uri "$Origin/v1/test-lab/wipe" `
    -ContentType "application/json" -Body $body -WebSession $session
  $resp | ConvertTo-Json -Depth 6
}

$envMap = Load-DevEnv
$origin = Resolve-StagingOrigin -EnvMap $envMap

switch ($Action) {
  "Start"      { Invoke-StartDev -CleanFirst $false; return }
  "CleanStart" { Invoke-StartDev -CleanFirst $true; return }
  "OpenLab"    { Invoke-OpenLab -Origin $origin; return }
  "Flags"      { Invoke-CheckFlags -Origin $origin; return }
  "Session"    { Invoke-CheckSession -Origin $origin; return }
  "InitEnv"    { Invoke-InitEnvDev; return }
  "Help"       { Get-Help $PSCommandPath -Detailed; return }
}

while ($true) {
  Write-Host ""
  Write-Host "=== DayNote 本地联调与测试助手 ===" -ForegroundColor Cyan
  Write-Host "当前测试服: $origin  |  .env.dev: $(if (Test-Path $EnvDevPath) { '已存在' } else { '未创建' })"
  Write-Host "  1) 启动隔离测试模式 (pnpm tauri dev)"
  Write-Host "  2) 清空本地测试数据 (.daynote-dev\) 并重新启动"
  Write-Host "  3) 在浏览器打开 Staging Test Lab 控制台 (/__test-lab)"
  Write-Host "  4) 查看 /v1/flags 功能开关评估结果"
  Write-Host "  5) 查看 /v1/test-lab/session 会话与支付网关模式"
  Write-Host "  6) 创建 Mock 测试账号 (需 TEST_LAB_SECRET)"
  Write-Host "  7) 重置单个测试账号 (需 TEST_LAB_SECRET)"
  Write-Host "  8) 清空 Staging 测试库 (需输入 WIPE_STAGING_DB 确认)"
  Write-Host "  9) 生成/刷新本地 .env.dev (默认指向 Staging)"
  Write-Host "  0) 退出"
  $choice = Read-Host "请选择操作编号"

  try {
    switch ($choice) {
      "1" { Invoke-StartDev -CleanFirst $false }
      "2" { Invoke-StartDev -CleanFirst $true }
      "3" { Invoke-OpenLab -Origin $origin }
      "4" { Invoke-CheckFlags -Origin $origin }
      "5" { Invoke-CheckSession -Origin $origin }
      "6" { Invoke-SeedMockAccount -Origin $origin -EnvMap $envMap }
      "7" { Invoke-ResetSingleAccount -Origin $origin -EnvMap $envMap }
      "8" { Invoke-WipeDatabase -Origin $origin -EnvMap $envMap }
      "9" { Invoke-InitEnvDev; $envMap = Load-DevEnv; $origin = Resolve-StagingOrigin -EnvMap $envMap }
      "0" { return }
      default { Write-Host "无效选项，请重新输入。" -ForegroundColor Yellow }
    }
  } catch {
    Write-Host "[错误] $($_.Exception.Message)" -ForegroundColor Red
  }
}
