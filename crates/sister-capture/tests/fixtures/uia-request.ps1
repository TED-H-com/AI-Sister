# windows_uia.rs rewrites `request` with a plain create-and-write while a fixture
# polls it. The read shares the file the way that writer opens it, so neither
# side can find the file refused because the other one has it open.
function Open-SisterUiaRequest {
    param([Parameter(Mandatory=$true)][string]$StateDir)
    try {
        return [IO.File]::Open((Join-Path $StateDir 'request'), [IO.FileMode]::Open, [IO.FileAccess]::Read, [IO.FileShare]'ReadWrite, Delete')
    } catch [System.IO.IOException] {
        # Not written yet, or held by something that shares nothing.
        return $null
    }
}

# One read. A rewrite landing between two reads would have its tail stitched
# onto what the first read returned. Every request is one short ASCII word.
function Read-SisterUiaRequestStream {
    param([Parameter(Mandatory=$true)][IO.Stream]$Stream)
    $bytes = New-Object byte[] 64
    $count = $Stream.Read($bytes, 0, $bytes.Length)
    return [Text.Encoding]::ASCII.GetString($bytes, 0, $count)
}

# '' means there is nothing new to act on; the next poll reads again.
function Read-SisterUiaRequest {
    param([Parameter(Mandatory=$true)][string]$StateDir)
    $stream = Open-SisterUiaRequest $StateDir
    if ($null -eq $stream) { return '' }
    try {
        return Read-SisterUiaRequestStream $stream
    } finally {
        $stream.Dispose()
    }
}
