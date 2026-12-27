$ErrorActionPreference='Stop'
$dst=Join-Path $PSScriptRoot 'target\release'
New-Item -ItemType Directory -Force -Path $dst | Out-Null
$archive=Join-Path $PSScriptRoot 'target\mpv-dev.7z'
$url='https://github.com/shinchiro/mpv-winbuild-cmake/releases/download/20261210/mpv-dev-x86_64-20261210-git-afd386480c.7z'
curl.exe --fail --location --silent --show-error --retry 2 $url -o $archive
if($LASTEXITCODE -ne 0 -or (Get-FileHash -LiteralPath $archive).Hash -ne '9f7cb0c52e4e1297aa5ab2e33fe59273b81646a8d93b9361042d8d4c875d3af5'){throw 'Invalid download.'}
tar.exe -xf $archive -C $dst libmpv-2.dll
if($LASTEXITCODE -ne 0 -or (Get-FileHash -LiteralPath "$dst\libmpv-2.dll").Hash -ne '0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A'){throw 'Failed to extract the engine.'}
