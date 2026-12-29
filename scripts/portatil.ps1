# Monta o zip da versão portátil a partir de um exe já compilado com "npm run tauri build"
# (o runtime do Visual C++ vai dentro do exe; o WebView2 vem com o Windows 10 e 11 atualizados).
param(
    [Parameter(Mandatory)][string]$Exe,
    [string]$Destino = '.'
)
$ErrorActionPreference = 'Stop'
$raiz = Split-Path $PSScriptRoot -Parent
$versao = (Get-Content (Join-Path $raiz 'src-tauri/tauri.conf.json') -Raw | ConvertFrom-Json).version
if (-not (Test-Path -LiteralPath $Exe -PathType Leaf)) { throw "Exe não encontrado: $Exe" }
New-Item -ItemType Directory -Force $Destino | Out-Null
$zip = Join-Path (Resolve-Path -LiteralPath $Destino) "ImagicTheLauncher_${versao}_portatil.zip"
$temp = Join-Path ([IO.Path]::GetTempPath()) "portatil-$([guid]::NewGuid())"
New-Item -ItemType Directory $temp | Out-Null
try {
    Copy-Item -LiteralPath $Exe (Join-Path $temp 'ImagicTheLauncher.exe')
    Copy-Item -LiteralPath (Join-Path $raiz 'LICENSE') $temp
    Set-Content (Join-Path $temp 'portatil.txt') -Encoding utf8 -Value @(
        'Versão portátil do ImagicTheLauncher.'
        'Enquanto este arquivo estiver ao lado do programa, preferências, backups, logs, cache e downloads ficam na pasta "dados".'
    )
    Compress-Archive -Path (Join-Path $temp '*') -DestinationPath $zip -Force
} finally {
    Remove-Item -LiteralPath $temp -Recurse -Force
}
Write-Output $zip
