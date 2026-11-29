# Stage pinned FFmpeg builds including librubberband for Windows installers.
param([ValidateSet("x64", "x86")][string]$Architecture = "x64")

$ErrorActionPreference = "Stop"

if ($Architecture -eq "x86") {
    $Version = "n9.0.3-1-g968749fb26"
    $ArchiveName = "ffmpeg-$Version-win32-gpl-9.0.zip"
    $Url = "https://github.com/defisym/FFmpeg-Builds-Win32/releases/download/autobuild-2026-11-28-19-44/$ArchiveName"
    $ExpectedSha256 = "979b5feb73fcaaf602f1900622594bf596595f7925a1c3f2b5fe29b8d2a3a39d"
} else {
    $Version = "9.1"
    $ArchiveName = "ffmpeg-$Version-essentials_build.zip"
    $Url = "https://github.com/GyanD/codexffmpeg/releases/download/$Version/$ArchiveName"
    $ExpectedSha256 = "b9bbbb3acece000cbeec994f856649354e52c773807841e78908374b24d658fd"
}
$TempDir = Join-Path ([System.IO.Path]::GetTempPath()) "dubora-ffmpeg-$([guid]::NewGuid())"
$Archive = Join-Path $TempDir $ArchiveName
$Extracted = Join-Path $TempDir "extracted"
$Destination = Join-Path $PSScriptRoot "../apps/desktop/src-tauri/resources/ffmpeg"

New-Item -ItemType Directory -Force $TempDir, $Extracted, $Destination | Out-Null
Write-Host "Downloading $Url ..."
Invoke-WebRequest -Uri $Url -OutFile $Archive

$ActualSha256 = (Get-FileHash -Algorithm SHA256 $Archive).Hash.ToLowerInvariant()
if ($ActualSha256 -ne $ExpectedSha256) {
    throw "FFmpeg checksum mismatch: expected $ExpectedSha256, got $ActualSha256"
}

Expand-Archive -Path $Archive -DestinationPath $Extracted
$BuildRoot = Get-ChildItem -Path $Extracted -Directory | Select-Object -First 1
if (-not $BuildRoot) {
    throw "FFmpeg archive has no build directory"
}

Copy-Item (Join-Path $BuildRoot.FullName "bin/ffmpeg.exe") $Destination -Force
Copy-Item (Join-Path $BuildRoot.FullName "bin/ffprobe.exe") $Destination -Force
if ($Architecture -eq "x86") {
    Copy-Item (Join-Path $BuildRoot.FullName "LICENSE.txt") (Join-Path $Destination "LICENSE") -Force
    "Source: $Url`nArchive SHA-256: $ActualSha256`nBuild scripts: https://github.com/defisym/FFmpeg-Builds-Win32" |
        Set-Content -Encoding utf8 (Join-Path $Destination "README.txt")
} else {
    Copy-Item (Join-Path $BuildRoot.FullName "LICENSE") $Destination -Force
    Copy-Item (Join-Path $BuildRoot.FullName "README.txt") $Destination -Force
}

# Fail early if the download ever drops rubberband.
$probe = & (Join-Path $Destination "ffmpeg.exe") -hide_banner -filters 2>&1 | Out-String
if ($probe -notmatch '(?m)^\s*\S+\s+rubberband\s+') {
    throw "Bundled FFmpeg is missing the rubberband filter"
}
& (Join-Path $Destination "ffmpeg.exe") -version 2>&1 |
    Out-File -Encoding utf8 (Join-Path $Destination "BUILD-INFO.txt")

Remove-Item -Recurse -Force $TempDir
Write-Host "Prepared FFmpeg $Version resources in $Destination"
