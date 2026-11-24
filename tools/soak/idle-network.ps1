<#
.SYNOPSIS
  Idle network check for AC-46 (DESIGN.md 4.18.1, RL-13, RL-24, ADR-0039).

.DESCRIPTION
  Starts Serux, leaves it alone for a set time, and writes down every TCP
  connection the Serux process (and its WebView2 children) has while it sits idle.
  A fresh install that has been told nothing should make no connection at all:
  no telemetry, no update check, no model endpoint. The result is a report you
  read; this script does not decide that the run passed.

  What it can and cannot show:
    - It lists TCP connections in every state, sampled every few seconds. A
      connection that opens and closes between two samples can be missed, so a
      short sample interval matters. UDP is listed too (Get-NetUDPEndpoint) but a
      UDP endpoint is a bound socket, not proof that anything was sent.
    - It does not read packets. For a real capture, run Wireshark or
      `pktmon` for the same period and compare. `-Pktmon` below starts the
      built-in one for you.
    - The Serux log has no entry for a refused connection (a refused target is
      reported to the dialog, not recorded), so the count of refusals is read from
      the window, not from here. Watch the window for any "network settings do
      not allow" message during the run: there should be none.

.PARAMETER Minutes
  How long to leave Serux idle. AC-46 asks for 60.

.PARAMETER ExePath
  The Serux program. Defaults to the release build in this repository.

.PARAMETER IntervalSeconds
  How often to look at the process's connections.

.PARAMETER ConfiguredEndpoint
  The "endpoint set up, no conversation" case (T67, AC-46). Before Serux starts,
  an endpoints.toml is written to the clean data folder. Its address is a
  listener this script opens on 127.0.0.1 (location "private"), so any request
  Serux made to the endpoint, even a "test connection" or a model list, would
  arrive there and be counted. Nothing is typed into the window: the expected
  count is 0 (RL-13, no telemetry, nothing is sent to an endpoint unasked).

.PARAMETER ConfiguredSearch
  The "search service enabled, no conversation" case (T93, AC-120). Before Serux
  starts, a search.toml is written to the clean data folder with an enabled
  SearXNG service whose address is a listener this script opens on 127.0.0.1, and
  one allowed domain. Any request Serux made to the service on its own, a
  heartbeat, a probe, a "test connection", would arrive there and be counted.
  Nothing is typed into the window: the expected count is 0 (RL-13, RL-24).

.PARAMETER Pktmon
  Also run `pktmon` for the same period (needs an elevated PowerShell) and leave
  the capture next to the report.

.EXAMPLE
  .\tools\soak\idle-network.ps1 -Minutes 60

.EXAMPLE
  .\tools\soak\idle-network.ps1 -Minutes 2 -IntervalSeconds 1   # a quick try

.EXAMPLE
  .\tools\soak\idle-network.ps1 -Minutes 60 -ConfiguredEndpoint  # AC-46, endpoint set up

.EXAMPLE
  .\tools\soak\idle-network.ps1 -Minutes 1 -IntervalSeconds 1 -ConfiguredEndpoint  # one minute try

.EXAMPLE
  .\tools\soak\idle-network.ps1 -Minutes 60 -ConfiguredEndpoint -ConfiguredSearch  # AC-120, service enabled
#>
[CmdletBinding()]
param(
  [int]$Minutes = 60,
  [string]$ExePath = "",
  [int]$IntervalSeconds = 5,
  [switch]$Pktmon,
  [switch]$ConfiguredEndpoint,
  [switch]$ConfiguredSearch
)

$ErrorActionPreference = "Stop"

if ($Minutes -lt 1) { throw "Minutes must be at least 1." }
if ($IntervalSeconds -lt 1) { throw "IntervalSeconds must be at least 1." }

$repo = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
if ($ExePath -eq "") { $ExePath = Join-Path $repo "target\release\serux.exe" }
if (-not (Test-Path $ExePath)) {
  throw "Serux was not found at $ExePath. Build it first (npm run tauri build) or pass -ExePath."
}

$stamp = Get-Date -Format "yyyyMMdd-HHmmss"
$outDir = Join-Path $repo "tools\soak\out"
New-Item -ItemType Directory -Force -Path $outDir | Out-Null
$report = Join-Path $outDir "idle-network-$stamp.txt"
$csv = Join-Path $outDir "idle-network-$stamp.csv"

# A clean data folder, so what is measured is a fresh install and not whatever the
# last session left behind. Serux reads SERUX_HOME for where it keeps things.
$home_ = Join-Path $env:TEMP "serux-idle-$stamp"
New-Item -ItemType Directory -Force -Path $home_ | Out-Null
$env:SERUX_HOME = $home_

# The stand-in for a model endpoint: a listener that counts every connection made
# to it. Serux must make none while nobody talks to the AI.
$listener = $null
$endpointPort = 0
$endpointHits = 0
if ($ConfiguredEndpoint) {
  $listener = New-Object System.Net.Sockets.TcpListener([System.Net.IPAddress]::Loopback, 0)
  $listener.Start()
  $endpointPort = ([System.Net.IPEndPoint]$listener.LocalEndpoint).Port
  $toml = @(
    'schema_version = 1',
    'default = "main"',
    '',
    '[[endpoint]]',
    'id = "main"',
    'name = "Idle check"',
    'protocol = "openai"',
    "base_url = `"http://127.0.0.1:$endpointPort/v1`"",
    'model = "idle-check"',
    'location = "private"'
  ) -join "`n"
  [System.IO.File]::WriteAllText((Join-Path $home_ "endpoints.toml"), $toml + "`n", (New-Object System.Text.UTF8Encoding($false)))
  Write-Host "Endpoint configured at 127.0.0.1:$endpointPort (counting connections to it)"
}

# The stand-in for a search service: the same, for web search (DESIGN.md 4.10.4).
$searchListener = $null
$searchPort = 0
$searchHits = 0
if ($ConfiguredSearch) {
  $searchListener = New-Object System.Net.Sockets.TcpListener([System.Net.IPAddress]::Loopback, 0)
  $searchListener.Start()
  $searchPort = ([System.Net.IPEndPoint]$searchListener.LocalEndpoint).Port
  $searchToml = @(
    'schema_version = 1',
    'default = "idle"',
    'allowed_domains = ["docs.example.test"]',
    '',
    '[[provider]]',
    'id = "idle"',
    'name = "Idle check"',
    'kind = "searxng"',
    "base_url = `"http://127.0.0.1:$searchPort`"",
    'enabled = true'
  ) -join "`n"
  [System.IO.File]::WriteAllText((Join-Path $home_ "search.toml"), $searchToml + "`n", (New-Object System.Text.UTF8Encoding($false)))
  Write-Host "Search service enabled at 127.0.0.1:$searchPort (counting connections to it)"
}

function Get-FamilyIds([int]$RootId) {
  # The process and everything it started (WebView2 runs as child processes).
  $all = Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId
  $ids = New-Object System.Collections.Generic.HashSet[int]
  [void]$ids.Add($RootId)
  $grew = $true
  while ($grew) {
    $grew = $false
    foreach ($p in $all) {
      if ($ids.Contains([int]$p.ParentProcessId) -and -not $ids.Contains([int]$p.ProcessId)) {
        [void]$ids.Add([int]$p.ProcessId)
        $grew = $true
      }
    }
  }
  return $ids
}

$pktmonOn = $false
if ($Pktmon) {
  $isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
  if (-not $isAdmin) { throw "-Pktmon needs an elevated PowerShell." }
  pktmon stop | Out-Null
  pktmon start --capture --file-name (Join-Path $outDir "idle-network-$stamp.etl") | Out-Null
  $pktmonOn = $true
}

Write-Host "Starting Serux with an empty data folder: $home_"
$proc = Start-Process -FilePath $ExePath -PassThru
$seen = @{}
$samples = 0
$started = Get-Date
$until = $started.AddMinutes($Minutes)

try {
  while ((Get-Date) -lt $until) {
    if ($proc.HasExited) { throw "Serux exited after $([int]((Get-Date) - $started).TotalSeconds) seconds." }
    $ids = Get-FamilyIds $proc.Id
    $samples += 1
    while ($listener -and $listener.Pending()) {
      $listener.AcceptTcpClient().Close()
      $endpointHits += 1
    }
    while ($searchListener -and $searchListener.Pending()) {
      $searchListener.AcceptTcpClient().Close()
      $searchHits += 1
    }
    foreach ($c in Get-NetTCPConnection -ErrorAction SilentlyContinue) {
      if ($ids.Contains([int]$c.OwningProcess)) {
        $key = "{0}|{1}:{2}|{3}:{4}|{5}" -f "tcp", $c.LocalAddress, $c.LocalPort, $c.RemoteAddress, $c.RemotePort, $c.OwningProcess
        if (-not $seen.ContainsKey($key)) {
          $seen[$key] = [pscustomobject]@{
            FirstSeen = (Get-Date).ToString("s")
            Protocol = "tcp"
            State = [string]$c.State
            Local = "$($c.LocalAddress):$($c.LocalPort)"
            Remote = "$($c.RemoteAddress):$($c.RemotePort)"
            ProcessId = $c.OwningProcess
            Process = (Get-Process -Id $c.OwningProcess -ErrorAction SilentlyContinue).ProcessName
          }
        }
      }
    }
    foreach ($u in Get-NetUDPEndpoint -ErrorAction SilentlyContinue) {
      if ($ids.Contains([int]$u.OwningProcess)) {
        $key = "{0}|{1}:{2}|{3}" -f "udp", $u.LocalAddress, $u.LocalPort, $u.OwningProcess
        if (-not $seen.ContainsKey($key)) {
          $seen[$key] = [pscustomobject]@{
            FirstSeen = (Get-Date).ToString("s")
            Protocol = "udp"
            State = "bound"
            Local = "$($u.LocalAddress):$($u.LocalPort)"
            Remote = ""
            ProcessId = $u.OwningProcess
            Process = (Get-Process -Id $u.OwningProcess -ErrorAction SilentlyContinue).ProcessName
          }
        }
      }
    }
    Start-Sleep -Seconds $IntervalSeconds
  }
}
finally {
  if ($listener) {
    while ($listener.Pending()) { $listener.AcceptTcpClient().Close(); $endpointHits += 1 }
    $listener.Stop()
  }
  if ($searchListener) {
    while ($searchListener.Pending()) { $searchListener.AcceptTcpClient().Close(); $searchHits += 1 }
    $searchListener.Stop()
  }
  if ($pktmonOn) { pktmon stop | Out-Null }
  if (-not $proc.HasExited) { Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue }
}

$rows = @($seen.Values | Sort-Object FirstSeen)
$rows | Export-Csv -NoTypeInformation -Encoding UTF8 -Path $csv

# Loopback is the app talking to its own WebView, which is expected. What matters
# is anything that leaves this machine.
$loopback = '^(127\.|::1$|\[::1\]$|0\.0\.0\.0$|::$)'
$external = @($rows | Where-Object { $_.Protocol -eq "tcp" -and $_.Remote -ne ":0" -and ($_.Remote -split ":")[0] -notmatch $loopback })

$lines = @()
$lines += "Serux idle network report"
$lines += "  started          : $($started.ToString('s'))"
$lines += "  minutes          : $Minutes (asked for $Minutes)"
$lines += "  samples taken    : $samples, one every $IntervalSeconds s"
$lines += "  data folder      : $home_ (empty at start)"
$lines += "  connections seen : $($rows.Count) (tcp and udp, any address)"
$lines += "  TCP leaving this machine : $($external.Count)"
if ($ConfiguredEndpoint) {
  $toEndpoint = @($rows | Where-Object { $_.Protocol -eq "tcp" -and $_.Remote -eq "127.0.0.1:$endpointPort" })
  $lines += "  endpoint configured      : 127.0.0.1:$endpointPort, no conversation started"
  $lines += "  connections to endpoint  : $endpointHits accepted, $($toEndpoint.Count) seen in samples (AC-46 expects 0 and 0)"
}
if ($ConfiguredSearch) {
  $toSearch = @($rows | Where-Object { $_.Protocol -eq "tcp" -and $_.Remote -eq "127.0.0.1:$searchPort" })
  $lines += "  search service enabled   : 127.0.0.1:$searchPort, no conversation started"
  $lines += "  connections to the service : $searchHits accepted, $($toSearch.Count) seen in samples (AC-120 expects 0 and 0)"
}
$lines += ""
if ($external.Count -gt 0) {
  $lines += "TCP connections to another machine (AC-46 expects none):"
  $lines += ($external | Format-Table FirstSeen, State, Local, Remote, Process -AutoSize | Out-String)
} else {
  $lines += "No TCP connection to another machine was seen between samples."
}
$lines += ""
$lines += "Everything seen is in $csv"
if ($pktmonOn) { $lines += "Packet capture: $outDir\idle-network-$stamp.etl (read with: pktmon etl2txt)" }
$lines += ""
$lines += "To read:"
$lines += "  * A connection shorter than $IntervalSeconds s can fall between two samples. Use -Pktmon for a capture."
$lines += "  * Serux's refusal count is not in this file: look at the window for any"
$lines += "    'network settings do not allow' message during the run. Expected: none."
$lines += "  * This script does not decide pass or fail. Paste this report and the CSV."
$lines | Tee-Object -FilePath $report
Write-Host "`nReport: $report"
