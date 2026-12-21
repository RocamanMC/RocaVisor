$appKey = "HKCU:\Software\Classes\Applications\rocavisor.exe"
$progId = "HKCU:\Software\Classes\RocaVisor.Image"
$exts = @(".png", ".jpg", ".jpeg", ".webp", ".gif", ".bmp", ".ico", ".tif", ".tiff", ".tga", ".qoi", ".svg", ".heic", ".heif", ".avif")

foreach ($ext in $exts) {
    $owp = "HKCU:\Software\Classes\$ext\OpenWithProgids"
    if (Test-Path $owp) {
        Remove-ItemProperty -Path $owp -Name "RocaVisor.Image" -ErrorAction SilentlyContinue
    }
}

if (Test-Path $appKey) { Remove-Item -Path $appKey -Recurse -Force }
if (Test-Path $progId) { Remove-Item -Path $progId -Recurse -Force }

Write-Host "RocaVisor eliminado del registro de 'Abrir con...'."
