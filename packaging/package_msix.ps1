<#
 Đóng gói NVIDIA Cache Mover thành MSIX + .msixupload cho Microsoft Store.
 Dùng:  powershell -File packaging\package_msix.ps1 `
          -IdentityName "12345Publisher.NVIDIACacheMover" `
          -Publisher "CN=XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX" `
          -PublisherDisplay "Tên nhà phát hành"
 Ba giá trị này lấy ở Partner Center > App identity. Không có chúng, gói chỉ để thử đóng gói.
 Store tự ký lại gói khi nhận, nên không cần chứng chỉ ký.
#>
param(
  [string]$IdentityName = "PLACEHOLDER.NVIDIACacheMover",
  [string]$Publisher = "CN=PLACEHOLDER",
  [string]$PublisherDisplay = "PLACEHOLDER",
  [string]$Sdk = "C:\Program Files (x86)\Windows Kits\10\bin\10.0.26100.0\x64"
)
$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot -Parent
Set-Location $root

$ver = (Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"(\d+)\.(\d+)\.(\d+)"' | Select-Object -First 1).Matches[0]
$version = "$($ver.Groups[1].Value).$($ver.Groups[2].Value).$($ver.Groups[3].Value).0"

cargo build --release --target-dir target\msix
if ($LASTEXITCODE) { throw "cargo build thất bại" }

$stage = "target\msix\stage"
Remove-Item $stage -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force "$stage\Assets" | Out-Null
Copy-Item target\msix\release\nvidia_cache_mover.exe $stage
Copy-Item packaging\Assets\* "$stage\Assets"
(Get-Content packaging\AppxManifest.xml -Raw -Encoding UTF8) `
  -replace '@IDENTITY_NAME@', $IdentityName -replace '@PUBLISHER@', $Publisher `
  -replace '@PUBLISHER_DISPLAY@', $PublisherDisplay -replace '@VERSION@', $version |
  Set-Content "$stage\AppxManifest.xml" -Encoding UTF8

$out = "target\msix\out"
New-Item -ItemType Directory -Force $out | Out-Null
$msix = "$out\NVIDIACacheMover_${version}_x64.msix"
Remove-Item $msix -ErrorAction SilentlyContinue
& "$Sdk\makeappx.exe" pack /d $stage /p $msix /o
if ($LASTEXITCODE) { throw "makeappx thất bại" }

# .msixupload = zip chứa file .msix (định dạng Partner Center nhận)
$upload = "$out\NVIDIACacheMover_${version}_x64.msixupload"
Remove-Item $upload, "$out\u.zip" -ErrorAction SilentlyContinue
Compress-Archive -Path $msix -DestinationPath "$out\u.zip"
Rename-Item "$out\u.zip" (Split-Path $upload -Leaf)
Write-Host "OK:`n  $msix`n  $upload"
