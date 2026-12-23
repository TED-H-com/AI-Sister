# windows_uia.rs rewrites the fixtures' request file while they poll it.
# Exercise the actual reader in the two states file sharing used to refuse.
$ErrorActionPreference = 'Stop'
if ($env:OS -ne 'Windows_NT') { throw 'This check needs Windows file sharing.' }
$fixtures = Join-Path $PSScriptRoot '../crates/sister-capture/tests/fixtures'
. (Join-Path $fixtures 'uia-request.ps1')

# The access and sharing Rust's std::fs::write opens the file with.
function Open-AsTheTestWrites {
    param([string]$Path)
    return [IO.File]::Open($Path, [IO.FileMode]::Create, [IO.FileAccess]::Write, [IO.FileShare]'ReadWrite, Delete')
}
function Test-Refused {
    param([scriptblock]$Open)
    try {
        (& $Open).Dispose()
        return $false
    } catch [System.IO.IOException] {
        return $true
    }
}
function Write-Ascii {
    param([IO.Stream]$Stream, [string]$Text)
    $bytes = [Text.Encoding]::ASCII.GetBytes($Text)
    $Stream.Write($bytes, 0, $bytes.Length)
    $Stream.Flush()
}
# A read of `top` that the test's rewrite to `bottom` lands behind: what a
# second read from the same position would return is the tail of the new word.
class SisterRewrittenStream : System.IO.MemoryStream {
    [int]$Reads = 0
    [int] Read([byte[]]$buffer, [int]$offset, [int]$count) {
        $this.Reads++
        $text = ''
        if ($this.Reads -eq 1) { $text = 'top' } elseif ($this.Reads -eq 2) { $text = 'tom' }
        $bytes = [Text.Encoding]::ASCII.GetBytes($text)
        [Array]::Copy($bytes, 0, $buffer, $offset, $bytes.Length)
        return $bytes.Length
    }
}

$dir = Join-Path ([IO.Path]::GetTempPath()) ('sister-uia-request-' + [Guid]::NewGuid().ToString('N'))
[IO.Directory]::CreateDirectory($dir) | Out-Null
$path = Join-Path $dir 'request'
$held = $null
$writer = $null
$failure = $null
try {
    if ((Read-SisterUiaRequest $dir) -cne '') { throw 'A request that was never written did not read as empty' }

    # A poll lands while the test still has the file open for writing.
    $held = Open-AsTheTestWrites $path
    Write-Ascii $held 'document'
    if (-not (Test-Refused { [IO.File]::OpenRead($path) })) {
        throw 'A plain read of a file being written was not refused; this is not the state the fixtures failed in'
    }
    if ((Read-SisterUiaRequest $dir) -cne 'document') { throw 'The reader did not read a request its writer still holds' }
    $held.Dispose()
    $held = $null
    if ((Read-SisterUiaRequest $dir) -cne 'document') { throw 'The reader did not read a finished request' }

    # The test rewrites the file while a poll has it open.
    $held = [IO.File]::OpenRead($path)
    if (-not (Test-Refused { Open-AsTheTestWrites $path })) {
        throw 'A plain read did not refuse the rewrite; this is not the state the test failed in'
    }
    $held.Dispose()
    $held = Open-SisterUiaRequest $dir
    if ($null -eq $held) { throw 'The reader could not open a finished request' }
    $writer = Open-AsTheTestWrites $path
    Write-Ascii $writer 'document-scrolled'
    $writer.Dispose()
    $writer = $null
    $held.Dispose()
    $held = $null
    if ((Read-SisterUiaRequest $dir) -cne 'document-scrolled') { throw 'A rewrite made under an open reader was not read back' }

    # A rewrite that lands behind the read is not stitched onto it.
    $rewritten = [SisterRewrittenStream]::new()
    $text = Read-SisterUiaRequestStream $rewritten
    if ($text -cne 'top' -or $rewritten.Reads -ne 1) {
        throw "A request rewritten mid-read came back as '$text' after $($rewritten.Reads) reads"
    }

    # Something that shares nothing has the file: nothing new, not an error.
    $held = [IO.File]::Open($path, [IO.FileMode]::Open, [IO.FileAccess]::ReadWrite, [IO.FileShare]::None)
    if ((Read-SisterUiaRequest $dir) -cne '') { throw 'A request held without sharing did not read as empty' }
    $held.Dispose()
    $held = $null

    # No fixture names the request file itself, and the scan found the two that take requests.
    $users = 0
    foreach ($file in Get-ChildItem -LiteralPath $fixtures -Filter '*.ps1') {
        if ($file.Name -eq 'uia-request.ps1') { continue }
        $text = [IO.File]::ReadAllText($file.FullName)
        if ($text -match '[''"]request[''"]') { throw "$($file.Name) names the request file instead of using the reader" }
        if ($text -match 'Read-SisterUiaRequest ') { $users++ }
    }
    if ($users -lt 2) { throw "Expected the WPF and Edge fixtures to use the reader; found $users" }
} catch {
    $failure = $_
} finally {
    if ($null -ne $writer) { $writer.Dispose() }
    if ($null -ne $held) { $held.Dispose() }
    Remove-Item -LiteralPath $dir -Recurse -Force -ErrorAction SilentlyContinue
}
if ($null -ne $failure) {
    [Console]::Error.WriteLine($failure.ToString())
    exit 1
}
Write-Host 'UIA request reader: unwritten, mid-write, rewritten under a reader, rewritten mid-read, unshared and fixture callers passed.'
