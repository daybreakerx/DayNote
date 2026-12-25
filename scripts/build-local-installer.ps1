<#
.SYNOPSIS
  异步或同步构建与正式发布等价的本地 Windows NSIS 安装包，输出至仓库忽略目录 local-builds\。

.DESCRIPTION
  - 默认通过 .githooks/pre-push 在推送分支时以 -Async 模式后台触发，不阻塞 git push。
  - 构建关闭 updater 签名产物（createUpdaterArtifacts=false），其余配置与正式 Release NSIS 安装包一致。
  - 构建产物同时写入带时间戳与 commit SHA 的历史文件及固定文件 local-builds\DayNote-latest-setup.exe，
    自动保留最近 KeepCount 份历史包，并在 local-builds\build-status.json 与 build-latest.log 记录状态。
#>

[CmdletBinding()]
param(
  [string]$CommitSha = "",
  [string]$Branch = "",
  [ValidateSet("pre-push", "manual")]
  [string]$Trigger = "manual",
  [switch]$Async,
  [int]$KeepCount = 5
)

$ErrorActionPreference = "Stop"

$RepoRoot = Split-Path -Parent $PSScriptRoot
$OutDir = Join-Path $RepoRoot "local-builds"
$StatusPath = Join-Path $OutDir "build-status.json"
$LogPath = Join-Path $OutDir "build-latest.log"
$OverrideConfigPath = Join-Path $OutDir ".tauri-local-override.json"

function Resolve-GitValue {
  param([string[]]$GitArgs, [string]$Fallback = "unknown")
  try {
    $out = & git -C $RepoRoot @GitArgs 2>$null
    if ($LASTEXITCODE -eq 0 -and $out) {
      return ($out | Select-Object -First 1).ToString().Trim()
    }
  } catch {}
  return $Fallback
}

if (-not $CommitSha) {
  $CommitSha = Resolve-GitValue -GitArgs @("rev-parse", "HEAD") -Fallback "unknown"
}
$ShortSha = if ($CommitSha.Length -ge 7) { $CommitSha.Substring(0, 7) } else { $CommitSha }
if (-not $Branch) {
  $Branch = Resolve-GitValue -GitArgs @("rev-parse", "--abbrev-ref", "HEAD") -Fallback "unknown"
}

if ($Async) {
  New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
  $argList = @(
    "-NoProfile",
    "-NonInteractive",
    "-ExecutionPolicy", "Bypass",
    "-File", "`"$PSCommandPath`"",
    "-CommitSha", "`"$CommitSha`"",
    "-Branch", "`"$Branch`"",
    "-Trigger", "`"$Trigger`"",
    "-KeepCount", "$KeepCount"
  )
  Start-Process -FilePath "powershell.exe" `
    -ArgumentList $argList `
    -WorkingDirectory $RepoRoot `
    -WindowStyle Hidden | Out-Null
  exit 0
}

function Write-BuildStatus {
  param([hashtable]$Payload)
  $json = $Payload | ConvertTo-Json -Depth 4
  [System.IO.File]::WriteAllText($StatusPath, $json, [System.Text.UTF8Encoding]::new($false))
}

function Send-BuildNotification {
  param(
    [string]$Title,
    [string]$Message,
    [bool]$IsError = $false
  )
  try {
    Add-Type -AssemblyName System.Windows.Forms -ErrorAction Stop
    Add-Type -AssemblyName System.Drawing -ErrorAction Stop
    $icon = New-Object System.Windows.Forms.NotifyIcon
    $icon.Icon = if ($IsError) {
      [System.Drawing.SystemIcons]::Error
    } else {
      [System.Drawing.SystemIcons]::Information
    }
    $icon.BalloonTipIcon = if ($IsError) {
      [System.Windows.Forms.ToolTipIcon]::Error
    } else {
      [System.Windows.Forms.ToolTipIcon]::Info
    }
    $icon.BalloonTipTitle = $Title
    $icon.BalloonTipText = $Message
    $icon.Visible = $true
    $icon.ShowBalloonTip(4000)
    Start-Sleep -Seconds 4
    $icon.Visible = $false
    $icon.Dispose()
  } catch {
    # Non-interactive or headless session: ignore notification errors.
  }
}

New-Item -ItemType Directory -Force -Path $OutDir | Out-Null

# Avoid concurrent builds fighting over target\release: skip duplicate SHA, supersede older SHA.
if (Test-Path $StatusPath) {
  try {
    $prev = Get-Content -Path $StatusPath -Raw -Encoding UTF8 | ConvertFrom-Json
    if ($prev.status -eq "building" -and $prev.pid) {
      $existingProc = Get-Process -Id ([int]$prev.pid) -ErrorAction SilentlyContinue
      if ($existingProc) {
        if ($prev.commit -eq $CommitSha) {
          exit 0
        }
        & taskkill /PID ([int]$prev.pid) /T /F 2>$null | Out-Null
        Start-Sleep -Milliseconds 500
      }
    }
  } catch {
    # Ignore corrupted previous status file.
  }
}

$startedAt = Get-Date
$tauriConf = Get-Content -Path (Join-Path $RepoRoot "src-tauri\tauri.conf.json") -Raw -Encoding UTF8 | ConvertFrom-Json
$version = "$($tauriConf.version)".Trim()

Write-BuildStatus @{
  status    = "building"
  pid       = $PID
  version   = $version
  commit    = $CommitSha
  shortSha  = $ShortSha
  branch    = $Branch
  trigger   = $Trigger
  startedAt = $startedAt.ToString("o")
  logPath   = $LogPath
}

$overrideJson = '{"bundle":{"createUpdaterArtifacts":false}}'
[System.IO.File]::WriteAllText($OverrideConfigPath, $overrideJson, [System.Text.UTF8Encoding]::new($false))

Push-Location $RepoRoot
try {
  $header = @(
    "================================================================",
    "DayNote Local NSIS Build",
    "Started : $($startedAt.ToString('yyyy-MM-dd HH:mm:ss'))",
    "Version : $version",
    "Commit  : $CommitSha ($Branch)",
    "Trigger : $Trigger",
    "PID     : $PID",
    "================================================================"
  ) -join "`r`n"
  [System.IO.File]::WriteAllText($LogPath, "$header`r`n", [System.Text.UTF8Encoding]::new($false))

  # Clear dev staging overrides so the local installer matches the production Release build.
  $env:DAYNOTE_CLOUD_URL = $null
  $env:DAYNOTE_CLOUD_CN_URL = $null
  $env:DAYNOTE_CLOUD_GLOBAL_URL = $null

  # Inherit Windows system proxy so Tauri bundler can download NSIS tools from GitHub reliably.
  if (-not $env:HTTPS_PROXY -and -not $env:HTTP_PROXY) {
    try {
      $inet = Get-ItemProperty -Path "HKCU:\Software\Microsoft\Windows\CurrentVersion\Internet Settings" -ErrorAction Stop
      if ($inet.ProxyEnable -eq 1 -and $inet.ProxyServer) {
        $proxyAddr = "$($inet.ProxyServer)".Trim()
        if ($proxyAddr -notmatch "^https?://") {
          $proxyAddr = "http://$proxyAddr"
        }
        $env:HTTP_PROXY = $proxyAddr
        $env:HTTPS_PROXY = $proxyAddr
        Add-Content -Path $LogPath -Encoding UTF8 -Value "Proxy   : $proxyAddr (from Windows Internet Settings)"
      }
    } catch {}
  }

  # Run via cmd.exe so Cargo/Tauri stderr progress lines neither abort under
  # PowerShell 5.1 ErrorActionPreference=Stop nor mix UTF-16LE into UTF-8 logs.
  $cmdLine = "chcp 65001>nul & pnpm tauri build --bundles nsis --config `"$OverrideConfigPath`" >> `"$LogPath`" 2>&1"
  $prevEap = $ErrorActionPreference
  $ErrorActionPreference = "Continue"
  try {
    & cmd.exe /d /c $cmdLine
    $exitCode = $LASTEXITCODE
  } finally {
    $ErrorActionPreference = $prevEap
  }
  if ($exitCode -ne 0) {
    throw "pnpm tauri build exited with code $exitCode"
  }

  $nsisDir = Join-Path $RepoRoot "target\release\bundle\nsis"
  $installer = Get-ChildItem -Path $nsisDir -Filter "*-setup.exe" -File |
    Sort-Object LastWriteTime -Descending |
    Select-Object -First 1
  if (-not $installer) {
    throw "No NSIS setup.exe found in $nsisDir"
  }

  $stamp = $startedAt.ToString("yyyyMMdd-HHmm")
  $archivedName = "DayNote_${version}_${stamp}_${ShortSha}_x64-setup.exe"
  $archivedPath = Join-Path $OutDir $archivedName
  $latestPath = Join-Path $OutDir "DayNote-latest-setup.exe"

  Copy-Item -Path $installer.FullName -Destination $archivedPath -Force
  Copy-Item -Path $installer.FullName -Destination $latestPath -Force

  if ($KeepCount -gt 0) {
    $oldInstallers = Get-ChildItem -Path $OutDir -Filter "DayNote_*_x64-setup.exe" -File |
      Sort-Object LastWriteTime -Descending |
      Select-Object -Skip $KeepCount
    foreach ($old in $oldInstallers) {
      Remove-Item -Path $old.FullName -Force -ErrorAction SilentlyContinue
    }
  }

  $finishedAt = Get-Date
  $durationSec = [Math]::Round(($finishedAt - $startedAt).TotalSeconds, 1)

  Write-BuildStatus @{
    status        = "success"
    pid           = $PID
    version       = $version
    commit        = $CommitSha
    shortSha      = $ShortSha
    branch        = $Branch
    trigger       = $Trigger
    startedAt     = $startedAt.ToString("o")
    finishedAt    = $finishedAt.ToString("o")
    durationSec   = $durationSec
    installerPath = $archivedPath
    latestPath    = $latestPath
    logPath       = $LogPath
  }

  Add-Content -Path $LogPath -Encoding UTF8 -Value "`r`n[SUCCESS] Built $archivedName in ${durationSec}s"
  Send-BuildNotification -Title "DayNote 安装包构建完成" -Message "$archivedName (${durationSec}s)"
} catch {
  $finishedAt = Get-Date
  $durationSec = [Math]::Round(($finishedAt - $startedAt).TotalSeconds, 1)
  $errMsg = $_.Exception.Message

  Write-BuildStatus @{
    status      = "failed"
    pid         = $PID
    version     = $version
    commit      = $CommitSha
    shortSha    = $ShortSha
    branch      = $Branch
    trigger     = $Trigger
    startedAt   = $startedAt.ToString("o")
    finishedAt  = $finishedAt.ToString("o")
    durationSec = $durationSec
    error       = $errMsg
    logPath     = $LogPath
  }

  Add-Content -Path $LogPath -Encoding UTF8 -Value "`r`n[FAILED] $errMsg (${durationSec}s)"
  Send-BuildNotification -Title "DayNote 安装包构建失败" -Message "$ShortSha - 请查看 local-builds/build-latest.log" -IsError $true
  exit 1
} finally {
  Pop-Location
}
