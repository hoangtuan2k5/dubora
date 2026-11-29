param([ValidateSet("x64", "x86")][string]$Architecture = "x64")
$ErrorActionPreference = "Stop"

$Version = "1.22.1"
$ExpectedSha256 = "7b091e012dcfef2f9cc965f2252041101b1840c748ffbc1c18ba047bd6508b1c"
$TempDir = Join-Path ([System.IO.Path]::GetTempPath()) "dubora-onnx-$([guid]::NewGuid())"
$Archive = Join-Path $TempDir "onnxruntime.zip"
$Extracted = Join-Path $TempDir "extracted"
$Destination = Join-Path $PSScriptRoot "../apps/desktop/src-tauri/resources/onnxruntime"

try {
    New-Item -ItemType Directory -Force $TempDir, $Destination | Out-Null
    Invoke-WebRequest -Uri "https://api.nuget.org/v3-flatcontainer/microsoft.ml.onnxruntime/$Version/microsoft.ml.onnxruntime.$Version.nupkg" -OutFile $Archive
    if ((Get-FileHash -Algorithm SHA256 $Archive).Hash.ToLowerInvariant() -ne $ExpectedSha256) {
        throw "ONNX Runtime package checksum mismatch"
    }
    Expand-Archive -Path $Archive -DestinationPath $Extracted
    Copy-Item (Join-Path $Extracted "runtimes/win-$Architecture/native/onnxruntime.dll") $Destination -Force
    Copy-Item (Join-Path $Extracted "LICENSE") $Destination -Force
} finally {
    if (Test-Path $TempDir) { Remove-Item -Recurse -Force $TempDir }
}
