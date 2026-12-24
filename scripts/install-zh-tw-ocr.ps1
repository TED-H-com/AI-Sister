# Microsoft Windows Server 2025 Languages and Optional Features ISO (linkid=2273506).
# Byte offsets from its UDF directory. Check every complete CAB before servicing.
$ErrorActionPreference = 'Stop'
if ($env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or [Environment]::OSVersion.Version.Build -ne 26100) {
    throw 'Expected a disposable Windows Server 2025 runner'
}
$url = 'https://software-static.download.prss.microsoft.com/dbazure/888969d5-f34g-4e03-ac9d-1f9786c66749/26100.1.240331-1435.ge_release_amd64fre_SERVER_LOF_PACKAGES_OEM.iso'
$folder = Join-Path $env:RUNNER_TEMP 'zh-TW'
New-Item -ItemType Directory -Path $folder | Out-Null
function Get-FeatureCab([string]$feature, [long]$block, [long]$size, [string]$digest) {
    $start = 2048L * ($block + 304)
    $end = $start + $size - 1
    $cab = Join-Path $folder "Microsoft-Windows-LanguageFeatures-$feature-Package~31bf3856ad364e35~amd64~~.cab"
    curl.exe -fsS --max-time 100 --retry 2 --max-filesize $size --range "$start-$end" -o $cab $url
    if ($LASTEXITCODE -or (Get-FileHash $cab).Hash -ne $digest) { throw "Invalid $feature CAB" }
    Write-Host "Verified $feature"
}
Get-FeatureCab 'Basic-zh-tw' 604765 71951572 'b2b7ed31ec127f2d9b72d2acb002febcb9c6aeff004a6b21d3b2137ff9e75671'
Get-FeatureCab 'Fonts-Hant' 665350 13530376 '2a91409e37e8a09992d39a2f11f513dbfa8a2ce4a49c5c310f96843886c62f89'
Get-FeatureCab 'OCR-zh-tw' 1004529 3363569 '0e5a09f63f0fb0e0437247b859a061802451447f2e89a3a75ddaac6a3820e291'
dism.exe /Online /Add-Capability /LimitAccess "/Source:$folder" /NoRestart /CapabilityName:Language.Basic~~~zh-TW~0.0.1.0 /CapabilityName:Language.Fonts.Hant~~~und-HANT~0.0.1.0 /CapabilityName:Language.OCR~~~zh-TW~0.0.1.0
if ($LASTEXITCODE -notin 0,3010) { throw "DISM failed ($LASTEXITCODE)" }
