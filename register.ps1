$ErrorActionPreference = 'Stop'
$dir=Join-Path $env:LOCALAPPDATA 'Programs\RustyMedia'
$exe=Join-Path $dir 'RustyMedia.exe'
$bin=Join-Path $PSScriptRoot 'target\release'
if(Test-Path -LiteralPath "$PSScriptRoot\RustyMedia.exe"){$bin=$PSScriptRoot}
$build=Join-Path $bin 'RustyMedia.exe'
if(!(Test-Path -LiteralPath $build)){throw 'Compile RustyMedia first.'}
$engine=Join-Path $bin 'libmpv-2.dll'
$expected='0CDEA144D82472C0FA7B74E6184D30CBEA123D2BCAD9F4F8DEC9BDED4FCCB62A'
if(!(Test-Path -LiteralPath $engine) -or (Get-FileHash -LiteralPath $engine).Hash -ne $expected){throw 'Missing or invalid engine. Run prepare-engine.ps1.'}
New-Item -Path $dir -ItemType Directory -Force | Out-Null
if((Test-Path -LiteralPath $exe) -and (Get-Item -LiteralPath $exe).VersionInfo.ProductName -ne 'RustyMedia'){throw 'An unrelated file exists.'}
if($bin -ne $dir){Copy-Item -LiteralPath $engine -Destination "$dir\libmpv-2.dll" -Force}
if((Get-FileHash -LiteralPath "$dir\libmpv-2.dll").Hash -ne $expected){throw 'Engine verification failed.'}
if($bin -ne $dir){Copy-Item -LiteralPath $build -Destination $exe -Force}
if($PSScriptRoot -ne $dir){
Copy-Item -LiteralPath "$PSScriptRoot\LICENSE-RustyFiles.txt" -Destination $dir
Copy-Item -LiteralPath "$PSScriptRoot\LICENSE" -Destination $dir -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force -Path "$dir\licenses" | Out-Null
if(Test-Path -LiteralPath "$PSScriptRoot\licenses"){Copy-Item -Path "$PSScriptRoot\licenses\*" -Destination "$dir\licenses" -Force}
}
$name='RustyMedia'
$cmd='"'+$exe+'" "%1"'
$icon='"'+$exe+'",0'
$apps='Software\RegisteredApplications'
$hkcu=[Microsoft.Win32.Registry]::CurrentUser
$prefix='RustyMedia'
$cap="Software\$prefix\Capabilities"
function Write-PlayerValue([string]$path,[string]$property,[string]$value){
    $key=[Microsoft.Win32.Registry]::CurrentUser.CreateSubKey($path)
    try {$key.SetValue($property,$value,[Microsoft.Win32.RegistryValueKind]::String)} finally {$key.Close()}
}
$handler='Software\Classes\Applications\RustyMedia.exe'
Write-PlayerValue $handler FriendlyAppName $name
Write-PlayerValue "$handler\shell\open\command" '' $cmd
Write-PlayerValue "$handler\DefaultIcon" '' $icon
Write-PlayerValue $cap ApplicationName $name
Write-PlayerValue $cap ApplicationDescription 'Reproductor independiente de video, audio e imagenes.'
Write-PlayerValue $cap ApplicationIcon $icon
$groups=Get-Content -Raw -LiteralPath "$PSScriptRoot\formats.txt" | ConvertFrom-StringData
foreach($group in $groups.Keys){
    $id="$prefix.$group"
    $root="Software\Classes\$id"
    Write-PlayerValue $root '' "$group - RustyMedia"
    Write-PlayerValue "$root\Application" ApplicationName $name
    Write-PlayerValue "$root\Application" ApplicationIcon $icon
    Write-PlayerValue "$root\DefaultIcon" '' $icon
    Write-PlayerValue "$root\shell\open\command" '' $cmd
    foreach($ext in $groups[$group].Split(' ')){
        Write-PlayerValue "$cap\FileAssociations" ".$ext" $id
        Write-PlayerValue "$handler\SupportedTypes" ".$ext" ''
        $key=[Microsoft.Win32.Registry]::CurrentUser.CreateSubKey("Software\Classes\.$ext\OpenWithProgids")
        try {$key.SetValue($id,[byte[]]@(),[Microsoft.Win32.RegistryValueKind]::None)} finally {$key.Close()}
        $verb=[Microsoft.Win32.Registry]::CurrentUser.CreateSubKey("Software\Classes\.$ext\shell\$prefix")
        try {$verb.SetValue('MUIVerb','Abrir con RustyMedia'); $verb.SetValue('Icon',$icon)} finally {$verb.Close()}
        $verbCmd=[Microsoft.Win32.Registry]::CurrentUser.CreateSubKey("Software\Classes\.$ext\shell\$prefix\command")
        try {$verbCmd.SetValue('',$cmd)} finally {$verbCmd.Close()}
    }
}
Write-PlayerValue $apps $name $cap
$programs=[Environment]::GetFolderPath('Programs')
$shell=New-Object -ComObject WScript.Shell
$link=$shell.CreateShortcut("$programs\$name.lnk")
$link.TargetPath=$exe
$link.WorkingDirectory=$dir
$link.IconLocation="$exe,0"
$link.Description='Biblioteca de videos, musica e imagenes'
$link.Save()
Add-Type -Namespace RustyMedia -Name Shell -MemberDefinition '[System.Runtime.InteropServices.DllImport("shell32.dll")] public static extern void SHChangeNotify(uint e, uint flags, System.IntPtr a, System.IntPtr b);'
[RustyMedia.Shell]::SHChangeNotify(0x08000000,0,[IntPtr]::Zero,[IntPtr]::Zero)
Get-Item -LiteralPath $exe,"$programs\$name.lnk" | Format-Table Name,Length
