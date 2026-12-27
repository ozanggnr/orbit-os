@echo off
setlocal
rem Orbit OS installer helper — downloads latest release, checks SHA-256, runs interactive setup.
rem No elevation, no registry edits, no silent install, no remote script evaluation.
powershell -NoProfile -ExecutionPolicy Bypass -Command ^
 "$ErrorActionPreference = 'Stop'; $ProgressPreference = 'SilentlyContinue';" ^
 "[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12;" ^
 "$repo = 'ozanggnr/orbit-os'; $ua = @{ 'User-Agent' = 'OrbitOS-Installer-Helper/1.0' };" ^
 "function Fail($m) { Write-Host ('Error: ' + $m) -ForegroundColor Red; exit 1 }" ^
 "Write-Host 'Checking latest Orbit OS release on GitHub...';" ^
 "$rel = $null;" ^
 "try { $rel = Invoke-RestMethod -Uri ('https://api.github.com/repos/' + $repo + '/releases/latest') -Headers $ua }" ^
 "catch {" ^
 "  if ($_.Exception.Response -and [int]$_.Exception.Response.StatusCode -eq 404) {" ^
 "    $all = @(Invoke-RestMethod -Uri ('https://api.github.com/repos/' + $repo + '/releases') -Headers $ua | Where-Object { -not $_.draft });" ^
 "    if ($all.Count -eq 0) { Fail 'No published release was found yet.' }" ^
 "    $pre = $all[0];" ^
 "    $ans = Read-Host ('No stable release yet. Use prerelease ' + $pre.tag_name + '? (Y/N)');" ^
 "    if ($ans -notmatch '^(?i)y(es)?$') { Write-Host 'Cancelled.'; exit 0 }" ^
 "    $rel = $pre" ^
 "  } else { Fail ('Could not reach GitHub Releases: ' + $_.Exception.Message) }" ^
 "}" ^
 "if ($rel.draft) { Fail 'Release is a draft.' }" ^
 "$exe = @($rel.assets | Where-Object { $_.name -like '*-setup.exe' })[0];" ^
 "$sum = @($rel.assets | Where-Object { $_.name -eq 'SHA256SUMS.txt' -or $_.name -eq 'SHA256SUMS' })[0];" ^
 "if (-not $exe) { Fail ('No *-setup.exe asset found in release ' + $rel.tag_name) }" ^
 "if (-not $sum) { Fail ('No SHA256SUMS checksum file found in release ' + $rel.tag_name) }" ^
 "$tmp = Join-Path $env:TEMP ('OrbitOS-Install-' + [Guid]::NewGuid().ToString('N').Substring(0,8));" ^
 "New-Item -ItemType Directory -Path $tmp -Force | Out-Null;" ^
 "try {" ^
 "  $exePath = Join-Path $tmp $exe.name; $sumPath = Join-Path $tmp $sum.name;" ^
 "  Write-Host ('Downloading ' + $exe.name + ' (' + $rel.tag_name + ')...');" ^
 "  Invoke-WebRequest -Uri $exe.browser_download_url -OutFile $exePath -Headers $ua -UseBasicParsing;" ^
 "  Invoke-WebRequest -Uri $sum.browser_download_url -OutFile $sumPath -Headers $ua -UseBasicParsing;" ^
 "  $expected = $null;" ^
 "  foreach ($line in (Get-Content $sumPath)) {" ^
 "    if ($line -match '^\s*([0-9a-fA-F]{64})\s+\*?(.+?)\s*$' -and $Matches[2] -eq $exe.name) { $expected = $Matches[1].ToLowerInvariant(); break }" ^
 "  }" ^
 "  if (-not $expected) { Fail ('Checksum entry not found for ' + $exe.name) }" ^
 "  $actual = (Get-FileHash -Path $exePath -Algorithm SHA256).Hash.ToLowerInvariant();" ^
 "  if ($actual -ne $expected) { Fail ('SHA-256 mismatch! Refusing to run installer. Expected ' + $expected + ', got ' + $actual) }" ^
 "  $sig = Get-AuthenticodeSignature -FilePath $exePath;" ^
 "  $pub = if ($sig.Status -eq 'Valid' -and $sig.SignerCertificate) { 'Signed by ' + $sig.SignerCertificate.Subject } else { 'Unsigned (Windows SmartScreen may warn)' };" ^
 "  Write-Host ('Version:   ' + $rel.tag_name);" ^
 "  Write-Host ('SHA-256:   ' + $actual + ' (verified)');" ^
 "  Write-Host ('Publisher: ' + $pub);" ^
 "  $go = Read-Host 'Install Orbit OS now? (Y/N)';" ^
 "  if ($go -notmatch '^(?i)y(es)?$') { Write-Host 'Cancelled.'; exit 0 }" ^
 "  $p = Start-Process -FilePath $exePath -Wait -PassThru;" ^
 "  if ($p.ExitCode -ne 0) { Fail ('Installer exited with code ' + $p.ExitCode) }" ^
 "  Write-Host 'Orbit OS setup finished.' -ForegroundColor Green" ^
 "} finally { Remove-Item -Path $tmp -Recurse -Force -ErrorAction SilentlyContinue }"
set "EC=%ERRORLEVEL%"
if not "%EC%"=="0" pause
exit /b %EC%
