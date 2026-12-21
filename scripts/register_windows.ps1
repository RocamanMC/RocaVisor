param(
    [string]$ExePath = "$PSScriptRoot\..\target\release\rocavisor.exe"
)

$resolved = Resolve-Path $ExePath -ErrorAction Stop
$exe = $resolved.Path

$appKey = "HKCU:\Software\Classes\Applications\rocavisor.exe"
New-Item -Path "$appKey\shell\open\command" -Force | Out-Null
Set-ItemProperty -Path $appKey -Name "FriendlyAppName" -Value "RocaVisor"
Set-ItemProperty -Path "$appKey\DefaultIcon" -Name "(Default)" -Value "`"$exe`",0" -ErrorAction SilentlyContinue
New-Item -Path "$appKey\DefaultIcon" -Force | Out-Null
Set-ItemProperty -Path "$appKey\DefaultIcon" -Name "(Default)" -Value "`"$exe`",0"
Set-ItemProperty -Path "$appKey\shell\open\command" -Name "(Default)" -Value "`"$exe`" `"%1`""

$progId = "HKCU:\Software\Classes\RocaVisor.Image"
New-Item -Path "$progId\DefaultIcon" -Force | Out-Null
New-Item -Path "$progId\shell\open\command" -Force | Out-Null
Set-ItemProperty -Path $progId -Name "(Default)" -Value "Imagen (RocaVisor)"
Set-ItemProperty -Path "$progId\DefaultIcon" -Name "(Default)" -Value "`"$exe`",0"
Set-ItemProperty -Path "$progId\shell\open\command" -Name "(Default)" -Value "`"$exe`" `"%1`""

$exts = @(".png", ".jpg", ".jpeg", ".webp", ".gif", ".bmp", ".ico", ".tif", ".tiff", ".tga", ".qoi", ".svg", ".heic", ".heif", ".avif")
New-Item -Path "$appKey\SupportedTypes" -Force | Out-Null
foreach ($ext in $exts) {
    Set-ItemProperty -Path "$appKey\SupportedTypes" -Name $ext -Value ""
    $owp = "HKCU:\Software\Classes\$ext\OpenWithProgids"
    New-Item -Path $owp -Force | Out-Null
    New-ItemProperty -Path $owp -Name "RocaVisor.Image" -PropertyType None -Value "" -Force | Out-Null
}

Write-Host "RocaVisor registrado en 'Abrir con...' para el usuario actual."
Write-Host "Ejecutable: $exe"
Write-Host "Puedes elegirlo como visor predeterminado en Configuración de Windows > Aplicaciones predeterminadas."
