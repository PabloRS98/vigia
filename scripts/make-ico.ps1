param(
    [Parameter(Mandatory = $true)][string]$PngPath,
    [Parameter(Mandatory = $true)][string]$IcoPath
)

$ErrorActionPreference = "Stop"

$pngBytes = [System.IO.File]::ReadAllBytes($PngPath)
$size = $pngBytes.Length

# ICO header (6 bytes) + 1 directory entry (16 bytes) + embedded PNG payload
$ms = New-Object System.IO.MemoryStream
$bw = New-Object System.IO.BinaryWriter($ms)

# Header: reserved (0), type (1 = icon), count (1)
$bw.Write([uint16]0)
$bw.Write([uint16]1)
$bw.Write([uint16]1)

# Directory entry: width (0=256), height (0=256), colorCount (0), reserved (0),
# planes (1), bitCount (32), bytesInRes, imageOffset (22)
$bw.Write([byte]0)
$bw.Write([byte]0)
$bw.Write([byte]0)
$bw.Write([byte]0)
$bw.Write([uint16]1)
$bw.Write([uint16]32)
$bw.Write([uint32]$size)
$bw.Write([uint32]22)

$bw.Write($pngBytes)
$bw.Flush()

[System.IO.File]::WriteAllBytes($IcoPath, $ms.ToArray())
$bw.Dispose()
$ms.Dispose()
Write-Output "Created $IcoPath ($($size + 22) bytes)"
