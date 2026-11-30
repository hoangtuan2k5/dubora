$ErrorActionPreference = "Stop"
$Destination = Join-Path $PSScriptRoot "../apps/desktop/src-tauri/resources/sea-g2p"
$Temporary = Join-Path ([System.IO.Path]::GetTempPath()) "dubora-sea-g2p-$([guid]::NewGuid()).dll"
try {
    New-Item -ItemType Directory -Force $Destination | Out-Null
    Invoke-WebRequest -Uri "https://github.com/pnnbao97/sea-g2p/releases/download/v0.11.0/sea_g2p_rs-windows-x86_64.dll" -OutFile $Temporary
    if ((Get-FileHash -Algorithm SHA256 $Temporary).Hash.ToLowerInvariant() -ne "4be75bd0b3a1ae7101dc6005928fa19125f2df88688db3c25338ab498d04a2ae") { throw "SEA-G2P checksum mismatch" }
    Copy-Item $Temporary (Join-Path $Destination "sea_g2p_rs.dll") -Force
} finally {
    Remove-Item -ErrorAction SilentlyContinue $Temporary
}
