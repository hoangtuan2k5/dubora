# Pin the official yt-dlp release for the binary, checksums, and notices.
param([ValidateSet("x64", "x86")][string]$Architecture = "x64")
$ErrorActionPreference = "Stop"

$Version = "2026.11.23"
$Release = "https://github.com/yt-dlp/yt-dlp/releases/download/$Version"
$TempDir = Join-Path ([System.IO.Path]::GetTempPath()) "dubora-ytdlp-$([guid]::NewGuid())"
$BinaryName = if ($Architecture -eq "x86") { "yt-dlp_x86.exe" } else { "yt-dlp.exe" }
$Binary = Join-Path $TempDir $BinaryName
$Checksums = Join-Path $TempDir "SHA2-256SUMS"
$Destination = Join-Path $PSScriptRoot "../apps/desktop/src-tauri/resources/yt-dlp"

New-Item -ItemType Directory -Force $TempDir, $Destination | Out-Null
Invoke-WebRequest -Uri "$Release/$BinaryName" -OutFile $Binary
Invoke-WebRequest -Uri "$Release/SHA2-256SUMS" -OutFile $Checksums

$ChecksumLine = Select-String -Path $Checksums -Pattern ("(^|\s)\*?" + [regex]::Escape($BinaryName) + '$') |
  Select-Object -First 1
if (-not $ChecksumLine) {
    throw "yt-dlp release checksum for $BinaryName is missing"
}
$ExpectedSha256 = $ChecksumLine.Line.Split()[0].ToLowerInvariant()
$ActualSha256 = (Get-FileHash -Algorithm SHA256 $Binary).Hash.ToLowerInvariant()
if ($ActualSha256 -ne $ExpectedSha256) {
    throw "yt-dlp checksum mismatch: expected $ExpectedSha256, got $ActualSha256"
}

Copy-Item $Binary (Join-Path $Destination "yt-dlp.exe") -Force
Invoke-WebRequest -Uri "https://raw.githubusercontent.com/yt-dlp/yt-dlp/$Version/LICENSE" -OutFile (Join-Path $Destination "LICENSE")
Invoke-WebRequest -Uri "https://raw.githubusercontent.com/yt-dlp/yt-dlp/$Version/THIRD_PARTY_LICENSES.txt" -OutFile (Join-Path $Destination "THIRD_PARTY_LICENSES.txt")
"Version: $Version`nBinary: $BinaryName`nBinary SHA-256: $ActualSha256`nSource: https://github.com/yt-dlp/yt-dlp/tree/$Version" |
    Set-Content -Encoding utf8 (Join-Path $Destination "BUILD-INFO.txt")
Remove-Item -Recurse -Force $TempDir
Write-Host "Prepared verified yt-dlp resource in $Destination"
