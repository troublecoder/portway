# Installs the built installer for this user, checks what it set up, and
# uninstalls it. It edits the user's own client settings: for a CI runner.
$ErrorActionPreference = "Stop"

function Check($what, $ok) {
    if (-not $ok) { throw "FAILED: $what" }
    Write-Host "ok: $what"
}

function Run($file, $arguments) {
    $process = Start-Process $file $arguments -PassThru
    # Without a handle taken while it runs, ExitCode stays empty.
    $null = $process.Handle
    if (-not $process.WaitForExit(120000)) { throw "$file did not finish" }
    Check "$(Split-Path $file -Leaf) $arguments" ($process.ExitCode -eq 0)
}

function Autostart {
    (Get-ItemProperty "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run").Portway
}

$app = "$env:LOCALAPPDATA\Programs\Portway"
$data = "$env:USERPROFILE\.config\portway"
$claude = "$env:USERPROFILE\.claude\settings.json"
$codex = "$env:USERPROFILE\.codex\config.toml"

Run "target\installer\portway-setup.exe" "/VERYSILENT /SUPPRESSMSGBOXES /receiver=100.64.0.1"
Check "the address is in portway.toml" ((Get-Content "$data\portway.toml" -Raw) -match "http://100\.64\.0\.1:8788/anthropic")
Check "it starts at sign-in" ((Autostart) -eq "`"$app\portway-tray.exe`"")

# A receiver that refuses at once, so the start does not wait for the network.
(Get-Content "$data\portway.toml" -Raw).Replace("100.64.0.1", "127.0.0.1") | Set-Content "$data\portway.toml" -NoNewline
$tray = Start-Process "$app\portway-tray.exe" -PassThru
$health = $null
foreach ($attempt in 1..60) {
    try { $health = Invoke-RestMethod "http://127.0.0.1:8787/__portway/health"; break } catch { Start-Sleep 1 }
}
Check "the tray app is forwarding" ($health.status -eq "ok")
$console = Invoke-WebRequest "http://127.0.0.1:8790/" -UseBasicParsing
Check "the console is served" ($console.StatusCode -eq 200)
Check "the tray app is still running" (-not $tray.HasExited)

# What the menu's connections leave behind.
New-Item -ItemType Directory -Force (Split-Path $claude), (Split-Path $codex) | Out-Null
Set-Content $claude '{"env":{"ANTHROPIC_BASE_URL":"http://127.0.0.1:8787/anthropic"},"model":"x"}'
Set-Content $codex "model_provider = `"portway`"`nmodel = `"x`"`n[model_providers.portway]`nname = `"portway`"`nbase_url = `"http://127.0.0.1:8787/codex`""
[Environment]::SetEnvironmentVariable("CLOUD_CODE_URL", "http://127.0.0.1:8787/agy", "User")

# An update keeps the file and the choice not to start at sign-in.
Remove-ItemProperty "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run" Portway
Run "target\installer\portway-setup.exe" "/VERYSILENT /SUPPRESSMSGBOXES /receiver=100.64.0.2"
Check "an update stops the running tray app" ($tray.HasExited)
Check "an update keeps portway.toml" ((Get-Content "$data\portway.toml" -Raw) -notmatch "100\.64\.0\.2")
Check "an update keeps the sign-in choice" ($null -eq (Autostart))

Run "$app\unins000.exe" "/VERYSILENT /SUPPRESSMSGBOXES"
# The uninstaller finishes from a copy of itself.
foreach ($attempt in 1..30) { if (Test-Path "$app\portway-tray.exe") { Start-Sleep 1 } else { break } }
Check "the program is gone" (-not (Test-Path "$app\portway-tray.exe"))
Check "Claude Code is disconnected" ((Get-Content $claude -Raw) -notmatch "8787" -and (Get-Content $claude -Raw) -match "model")
Check "Codex is disconnected" ((Get-Content $codex -Raw) -notmatch "portway" -and (Get-Content $codex -Raw) -match "model")
Check "Antigravity CLI is disconnected" ($null -eq [Environment]::GetEnvironmentVariable("CLOUD_CODE_URL", "User"))
Check "the configuration and history stay" ((Test-Path "$data\portway.toml") -and (Test-Path "$data\db.sqlite3"))
