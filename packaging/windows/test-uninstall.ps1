# Run only inside a Windows QA VM. Installs and removes the specified local build.
param(
    [Parameter(Mandatory=$true)][string]$Installer,
    [Parameter(Mandatory=$true)][string]$ResultsDir
)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$msi = $Installer.EndsWith('.msi')
$family = if ($msi) { 'QPackMsi' } else { 'QPackNsis' }
$dest = if ($msi) { "$env:ProgramFiles\QPack" } else { "$env:LOCALAPPDATA\QPack" }
$exe = "$dest\qpack.exe"
$root = 'HKCU:\Software\Classes'
$menu = $family + 'Menu'
$exts = 'zip jar apk ipa epub cbz 7z rar tar gz tgz zst zstd tzst bz2 tbz tbz2 xz txz iso cab dmg wim esd rpm deb lzh lha arj cpio z01 r00'.Split(' ')
$types = 'zip 7z rar tar gz zst archive'.Split(' ')
$keys = @($exts | ForEach-Object {".$_"}) + @($types | ForEach-Object {"QPack.$_"}) + @('*\shell\QPackMenu','Directory\shell\QPackMenu')
function Assert-Result($condition, $label) {
    if (!$condition) { throw "$label failed" }
    Write-Output "PASS $label"
}
function Remove-TestDefault($ext) {
    $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey("Software\Classes\.$ext", $true)
    try { $key.DeleteValue('', $false) } finally { $key.Close() }
}
function Get-QPackDesktop {
    Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*','HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*' |
        Where-Object DisplayName -eq 'QPack'
}
function Save-Classes($dir) {
    New-Item -ItemType Directory -Path $dir | Out-Null
    $i = 0
    foreach ($key in $keys) {
        $i++
        if (Test-Path -LiteralPath "$root\$key") {
            reg.exe export "HKCU\Software\Classes\$key" "$dir\$i.reg" /y | Out-Null
            if ($LASTEXITCODE) {throw "export $key"}
        }
    }
}
function Test-Classes($before,$after) {
    $i = 0
    foreach ($key in $keys) {
        $i++
        if (!(Test-Path "$before\$i.reg") -and !(Test-Path "$after\$i.reg")) {continue}
        if (!(Test-Path "$before\$i.reg") -or !(Test-Path "$after\$i.reg") -or
            (Get-FileHash "$before\$i.reg").Hash -ne (Get-FileHash "$after\$i.reg").Hash) { throw "changed: $key" }
    }
    Write-Output "PASS $i original registry keys (including Store)"
}
function Test-Registration {
    foreach ($type in $types) {
        $cmd = (Get-Item -LiteralPath "$root\$family.$type\shell\open\command").GetValue('')
        if ($cmd -ne ('"' + $exe + '" "%1"')) {throw "wrong command $cmd"}
    }
    foreach ($e in $exts) {
        $list = Get-Item -LiteralPath "$root\.$e\OpenWithProgids"
        if (!($list.GetValueNames() -like "$family.*")) {throw "missing .$e"}
    }
    Assert-Result ((Get-Item "$root\.zip").GetValue('') -eq $script:previous) 'existing default unchanged'
    Write-Output "PASS $($types.Count) file classes and $($exts.Count) OpenWith entries"
}
if ((Get-Process qpack -ErrorAction Ignore) -or (Get-QPackDesktop) -or
    (Test-Path "$env:ProgramFiles\QPack") -or (Test-Path "$env:LOCALAPPDATA\QPack") -or
    (Test-Path 'HKCU:\Software\qpack\QPack') -or (Test-Path "$root\$family.*") -or
    (Test-Path -LiteralPath "$root\*\shell\$menu") -or (Test-Path "$root\Directory\shell\$menu")) {
    throw 'Use a VM without any other offline installation or running QPack process'
}
$store = Get-AppxPackage -Name qsw745.QPack
if (!$store -or $store.Status -ne 'Ok') {throw 'This coexistence test needs the Store app'}
$store.PackageFullName
$work = Join-Path $env:TEMP ('QPack-shell-' + [guid]::NewGuid().ToString('N'))
New-Item -Type Directory $work | Out-Null
New-Item -Type Directory $ResultsDir | Out-Null
$pkg = Join-Path $work (Split-Path -Leaf $Installer)
Copy-Item $Installer $pkg
Assert-Result ((Get-FileHash $pkg).Hash -eq (Get-FileHash $Installer).Hash) 'installer bytes'
Save-Classes "$ResultsDir\before"
$previous = (Get-Item "$root\.zip").GetValue('')
$seeded = $null -eq $previous
if ($seeded) {
    $previous = 'CompressedFolder'
    Set-Item -Path "$root\.zip" -Value $previous
}
$changed = $false
try {
    if ($msi) {
        $install = Start-Process msiexec.exe -ArgumentList '/i',($pkg | ForEach-Object { '"' + $_ + '"' }),'/passive','/norestart',"/L*v",('"' + $work + '\install.log"') -Wait -PassThru
        Copy-Item "$work\install.log" $ResultsDir
    } else {
        $install = Start-Process $pkg -ArgumentList '/S','/NS' -Wait -PassThru
    }
    Assert-Result ($install.ExitCode -eq 0 -and (Test-Path $exe)) "install $family"
    Test-Registration
    if (!$msi) {
        $update = Start-Process $pkg -ArgumentList '/S','/NS','/UPDATE' -Wait -PassThru
        Assert-Result ($update.ExitCode -eq 0) 'NSIS update'
        Test-Registration
    }
    $appData = $env:APPDATA
    $env:APPDATA = "$work\config"
    $env:WEBVIEW2_USER_DATA_FOLDER = "$work\webview"
    New-Item -Type Directory "$env:APPDATA\com.qpack.app" -Force|Out-Null
    '{"closeToTray":false}'|Set-Content "$env:APPDATA\com.qpack.app\settings.json" -Encoding ascii
    $p = Start-Process $exe -PassThru
    try {
        for ($i=0; $i -lt 60; $i++) {
            Start-Sleep -Milliseconds 500
            $p.Refresh()
            if ($p.MainWindowHandle -and (Test-Path "$root\Directory\shell\$menu\shell\03_compress_dialog\command")) {break}
        }
        Assert-Result ($p.MainWindowHandle -ne 0) 'real application window'
        foreach ($kind in '*','Directory') {
            $children = Get-ChildItem -LiteralPath "$root\$kind\shell\$menu\shell"
            $n = if ($kind -eq '*') {9} else {3}
            Assert-Result ($children.Count -eq $n) "$n commands for $kind"
            foreach ($child in $children) {
                if (!(Get-Item -LiteralPath ($child.PSPath+'\command')).GetValue('').StartsWith('"' + $exe + '" ')) {throw 'command owner'}
            }
        }
    } finally {
        if (!$p.HasExited) { $null = $p.CloseMainWindow(); if (!$p.WaitForExit(5000)) {$p.Kill()} }
    }
    $env:APPDATA = $appData
    Remove-Item Env:WEBVIEW2_USER_DATA_FOLDER
    $seven = Get-Item "$root\.7z"
    if ($seven.GetValue('') -eq "$family.7z" -and (Test-Path "$ResultsDir\before\7.reg")) {
        Set-Item "$root\.7z" -Value 'QPackTest.Other'
        $changed = $true
    }
    if ($msi) {
        $product = (Get-QPackDesktop).PSChildName
        if ($product -notmatch '^\{[a-f0-9-]{36}\}$') {throw 'unexpected MSI product'}
        $un = Start-Process msiexec.exe -ArgumentList '/x',$product,'/passive','/norestart','/L*v',('"' + $work + '\remove.log"') -Wait -PassThru
        Copy-Item "$work\remove.log" $ResultsDir
    } else {
        $un = Start-Process "$dest\uninstall.exe" -ArgumentList '/S' -Wait -PassThru
    }
    Assert-Result ($un.ExitCode -eq 0 -and !(Test-Path $exe) -and !(Get-QPackDesktop)) 'uninstalled'
    Assert-Result (!(Test-Path "$root\$family.*") -and !(Test-Path -LiteralPath "$root\*\shell\$menu") -and !(Test-Path "$root\Directory\shell\$menu")) 'no offline classes or menus'
    if ($changed) {Assert-Result ((Get-Item "$root\.7z").GetValue('') -eq 'QPackTest.Other') 'later user choice preserved'}
    Assert-Result ((Get-Item "$root\.zip").GetValue('') -eq $previous) 'original default preserved'
} finally {
    if ($seeded -and (Get-Item "$root\.zip").GetValue('') -eq $previous) {
        Remove-TestDefault zip
    }
    if ($changed -and (Get-Item "$root\.7z").GetValue('') -eq 'QPackTest.Other') {
        Remove-TestDefault 7z
    }
}
Save-Classes "$ResultsDir\after"
Test-Classes "$ResultsDir\before" "$ResultsDir\after"
$end = Get-AppxPackage -Name qsw745.QPack
Assert-Result ($store.PackageFullName -eq $end.PackageFullName -and $end.Status -eq 'Ok') 'Store package'
Remove-Item -LiteralPath $work -Recurse -Force
