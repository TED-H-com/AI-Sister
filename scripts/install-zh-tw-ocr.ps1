# Microsoft Windows Server 2025 Languages and Optional Features ISO (linkid=2273506).
# Byte offsets from its UDF directory. Check every complete CAB before servicing.
$ErrorActionPreference = 'Stop'
if ($env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or [Environment]::OSVersion.Version.Build -ne 26100) {
    throw 'Expected a disposable Windows Server 2025 runner'
}
$url = 'https://software-static.download.prss.microsoft.com/dbazure/888969d5-f34g-4e03-ac9d-1f9786c66749/26100.1.240331-1435.ge_release_amd64fre_SERVER_LOF_PACKAGES_OEM.iso'
function Install-FeatureCab([string]$feature, [long]$block, [long]$size, [string]$digest) {
    $start = 2048L * ($block + 304)
    $end = $start + $size - 1
    $cab = Join-Path $env:RUNNER_TEMP "Microsoft-Windows-LanguageFeatures-$feature-Package~31bf3856ad364e35~amd64~~.cab"
    try {
        curl.exe -fsS --max-time 100 --retry 2 --max-filesize $size --range "$start-$end" -o $cab $url
        if ($LASTEXITCODE -or (Get-FileHash $cab).Hash -ne $digest) { throw "Invalid $feature CAB" }
        Write-Host "Servicing $feature"
        dism.exe /Online /Add-Package /NoRestart "/PackagePath:$cab"
        if ($LASTEXITCODE -notin 0,3010) { throw "DISM failed ($LASTEXITCODE)" }
    } finally {
        Remove-Item $cab -Force -ErrorAction SilentlyContinue
    }
}
Install-FeatureCab 'OCR-zh-tw' 1004529 3363569 '0e5a09f63f0fb0e0437247b859a061802451447f2e89a3a75ddaac6a3820e291'
