param(
    [Parameter(Mandatory = $true)]
    [string]$Folder,
    [string]$Output = ""
)

$ErrorActionPreference = "Stop"

if ([string]::IsNullOrWhiteSpace($Output)) {
    $appData = if ($env:APPDATA) { $env:APPDATA } else { $env:HOME }
    $outDir = Join-Path $appData "RocaVisor"
    if (-not (Test-Path $outDir)) {
        New-Item -ItemType Directory -Path $outDir -Force | Out-Null
    }
    $Output = Join-Path $outDir "ocr_index.json"
}

if (-not (Test-Path $Folder)) {
    Write-Error "La carpeta no existe: $Folder"
    exit 1
}

Add-Type -AssemblyName System.Runtime.WindowsRuntime
$null = [Windows.Storage.StorageFile, Windows.Storage, ContentType = WindowsRuntime]
$null = [Windows.Storage.FileAccessMode, Windows.Storage, ContentType = WindowsRuntime]
$null = [Windows.Graphics.Imaging.BitmapDecoder, Windows.Graphics.Imaging, ContentType = WindowsRuntime]
$null = [Windows.Graphics.Imaging.SoftwareBitmap, Windows.Graphics.Imaging, ContentType = WindowsRuntime]
$null = [Windows.Media.Ocr.OcrEngine, Windows.Media.Ocr, ContentType = WindowsRuntime]
$null = [Windows.Media.Ocr.OcrResult, Windows.Media.Ocr, ContentType = WindowsRuntime]

$asTaskGeneric = ([System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object {
    $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1'
})[0]

function Await-WinRT($AsyncOp, $ResultType) {
    $netTask = $asTaskGeneric.MakeGenericMethod($ResultType).Invoke($null, @($AsyncOp))
    $netTask.Wait(-1) | Out-Null
    return $netTask.Result
}

$engine = [Windows.Media.Ocr.OcrEngine]::TryCreateFromUserProfileLanguages()
if ($null -eq $engine) {
    $lang = New-Object Windows.Globalization.Language("es-ES")
    $engine = [Windows.Media.Ocr.OcrEngine]::TryCreateFromLanguage($lang)
}
if ($null -eq $engine) {
    Write-Error "No hay un motor OCR de Windows disponible."
    exit 2
}

# Cargar índice previo para indexado incremental
$index = @{}
if (Test-Path $Output) {
    try {
        $raw = Get-Content -Path $Output -Raw -Encoding UTF8
        if ($raw) {
            $parsed = $raw | ConvertFrom-Json
            foreach ($prop in $parsed.PSObject.Properties) {
                $index[$prop.Name] = @{
                    size  = [int64]$prop.Value.size
                    mtime = [int64]$prop.Value.mtime
                    text  = [string]$prop.Value.text
                }
            }
        }
    } catch {
        $index = @{}
    }
}

$supported = @(".png", ".jpg", ".jpeg", ".webp", ".bmp", ".gif", ".tif", ".tiff")
$files = Get-ChildItem -Path $Folder -File | Where-Object {
    $supported -contains $_.Extension.ToLowerInvariant()
}

$total = $files.Count
$done = 0
$processed = 0
$skipped = 0

foreach ($f in $files) {
    $done++
    $key = $f.FullName.ToLowerInvariant()
    $size = [int64]$f.Length
    $mtime = [int64]([DateTimeOffset]$f.LastWriteTimeUtc).ToUnixTimeSeconds()

    if ($index.ContainsKey($key)) {
        $prev = $index[$key]
        if ($prev.size -eq $size -and $prev.mtime -eq $mtime) {
            $skipped++
            continue
        }
    }

    $text = ""
    try {
        $storageFile = Await-WinRT ([Windows.Storage.StorageFile]::GetFileFromPathAsync($f.FullName)) ([Windows.Storage.StorageFile])
        $stream = Await-WinRT ($storageFile.OpenAsync([Windows.Storage.FileAccessMode]::Read)) ([Windows.Storage.Streams.IRandomAccessStream])
        try {
            $decoder = Await-WinRT ([Windows.Graphics.Imaging.BitmapDecoder]::CreateAsync($stream)) ([Windows.Graphics.Imaging.BitmapDecoder])
            $bitmap = Await-WinRT ($decoder.GetSoftwareBitmapAsync()) ([Windows.Graphics.Imaging.SoftwareBitmap])
            try {
                $result = Await-WinRT ($engine.RecognizeAsync($bitmap)) ([Windows.Media.Ocr.OcrResult])
                if ($result -and $result.Text) {
                    $text = ($result.Text -replace '\s+', ' ').Trim()
                }
            } finally {
                if ($bitmap -is [IDisposable]) { $bitmap.Dispose() }
            }
        } finally {
            if ($stream -is [IDisposable]) { $stream.Dispose() }
        }
    } catch {
        $text = ""
    }

    $index[$key] = @{
        size  = $size
        mtime = $mtime
        text  = $text
    }
    $processed++
    Write-Output "PROGRESS $done/$total"
}

$tmp = "$Output.tmp"
$json = $index | ConvertTo-Json -Depth 4 -Compress
[System.IO.File]::WriteAllText($tmp, $json, (New-Object System.Text.UTF8Encoding($false)))
Move-Item -Path $tmp -Destination $Output -Force

Write-Output "DONE total=$total processed=$processed skipped=$skipped"
