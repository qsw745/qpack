# 在 Windows 11 的独立目录中解包并运行 QPack，不安装 MSIX，不注册菜单或文件关联。
param(
    [Parameter(Mandatory=$true)][string]$Package,
    [Parameter(Mandatory=$true)][string]$ResultsDir,
    [string]$CoveSample = "",
    [int]$TimeoutSeconds = 60
)
$ErrorActionPreference = "Stop"
$Package = (Resolve-Path -LiteralPath $Package).Path
$Arch = [IO.Path]::GetFileNameWithoutExtension($Package).Split('_')[-1]
if ($Arch -notin @("arm64","x64")) { throw "未知包架构 $Arch" }
$Trial = Join-Path $env:LOCALAPPDATA ("QPack-Isolated\" + $Arch + "-" + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Force -Path $Trial,$ResultsDir | Out-Null
$Report = Join-Path (Resolve-Path -LiteralPath $ResultsDir).Path "isolated-$Arch"
$App = Join-Path $Trial "app"
$Exe = Join-Path $App "qpack.exe"
$Engine = Join-Path $App "binaries\7z.exe"
$Rows = [Collections.Generic.List[object]]::new()
function Get-StoreState {
    $Current = Get-AppxPackage -Name "qsw745.QPack" | Select-Object PackageFullName,Status,Version,Architecture
    return ($Current | ConvertTo-Json -Compress)
}
function Get-Digest([string]$Path) {
    return (Get-FileHash -Algorithm SHA256 -LiteralPath $Path).Hash
}
function Test-Result([string]$Name, [bool]$Passed, [string]$Note = "", [long]$TimeMs = 0, [long]$PeakBytes = 0) {
    $Status = if ($Passed) { "PASS" } else { "FAIL" }
    $Rows.Add([pscustomobject]@{Name=$Name;Status=$Status;ElapsedMs=$TimeMs;PeakWorkingSetBytes=$PeakBytes;Detail=$Note})
    Write-Host "$Status $Name $TimeMs ms"
    if (-not $Passed) { throw "$Name $Note" }
}
function Invoke-QPack([string]$Action,[string]$File,[string]$Expected) {
    $Stopwatch = [Diagnostics.Stopwatch]::StartNew()
    $Process = Start-Process -FilePath $Exe -ArgumentList @($Action,('"' + $File + '"')) -WorkingDirectory $App -PassThru
    [long]$Peak = 0
    while (-not $Process.WaitForExit(75)) {
        $Process.Refresh()
        if ($Process.HasExited) { break }
        $Peak = [Math]::Max($Peak,$Process.PeakWorkingSet64)
        if ($Stopwatch.Elapsed.TotalSeconds -gt $TimeoutSeconds) {
            if (-not $Process.HasExited) { $Process.Kill() }
            Test-Result "$Action $([IO.Path]::GetFileName($File))" $false "超时" $Stopwatch.ElapsedMilliseconds $Peak
        }
    }
    $Stopwatch.Stop()
    $Ok = $Process.ExitCode -eq 0 -and (Test-Path -LiteralPath $Expected -PathType Leaf)
    Test-Result "$Action $([IO.Path]::GetFileName($File))" $Ok "进程退出码 $($Process.ExitCode) · $Expected" $Stopwatch.ElapsedMilliseconds $Peak
}
$Before = Get-StoreState
$Saved = @{}
foreach ($Key in @("APPDATA","LOCALAPPDATA","WEBVIEW2_USER_DATA_FOLDER","QPACK_NO_SHELL_INTEGRATION","TEMP","TMP")) {
    $Saved[$Key] = [Environment]::GetEnvironmentVariable($Key, "Process")
}
try {
    $MakeAppx = Get-ChildItem "C:\Program Files (x86)\Windows Kits\10\bin\*\x64\makeappx.exe" |
        Sort-Object FullName -Descending | Select-Object -First 1
    Copy-Item -LiteralPath $Package -Destination "$Trial\local.msix"
    & $MakeAppx.FullName unpack /p "$Trial\local.msix" /d $App /o > "$Report-unpack.log"
    Test-Result "MSIX 独立解包" ($LASTEXITCODE -eq 0) (Get-Digest "$Trial\local.msix")
    [xml]$Manifest = Get-Content -LiteralPath "$App\AppxManifest.xml" -Raw -Encoding UTF8
    Test-Result "目标架构与版本" ($Manifest.Package.Identity.ProcessorArchitecture -eq $Arch -and
        $Manifest.Package.Identity.Name -eq "qsw745.QPack" -and
        [version]$Manifest.Package.Identity.Version -ge [version]"0.2.0.0") $Manifest.Package.Identity.Version
    $env:APPDATA = "$Trial\Roaming"
    $env:LOCALAPPDATA = "$Trial\Local"
    $env:TEMP = "$Trial\Temp"
    $env:TMP = $env:TEMP
    $env:WEBVIEW2_USER_DATA_FOLDER = "$Trial\WebView"
    $env:QPACK_NO_SHELL_INTEGRATION = "1"
    New-Item -ItemType Directory -Path "$env:APPDATA\com.qpack.app",$env:LOCALAPPDATA,$env:TEMP | Out-Null
    [IO.File]::WriteAllText("$env:APPDATA\com.qpack.app\settings.json",
        '{"closeToTray":false,"autoCloseProgressWindow":true,"openFolderAfterExtract":false,"openFolderAfterCompress":false}',
        [Text.UTF8Encoding]::new($false))
    foreach ($Ext in @("zip","7z")) {
        $Root = New-Item -ItemType Directory -Path "$Trial\往返 $Ext"
        $Source = "$Root\安装 说明 🔍.txt"
        [IO.File]::WriteAllText($Source, ("QPack 多语言文件 雪 臺灣 日本語 한글 🔎" * 5000))
        $Hash = Get-Digest $Source
        $Archive = [IO.Path]::ChangeExtension($Source, $Ext)
        Invoke-QPack "--compress-$Ext" $Source $Archive
        & $Engine t -y -- $Archive > "$Report-$Ext-test.log"
        Test-Result "$Ext 引擎完整性" ($LASTEXITCODE -eq 0) (Get-Digest $Archive)
        $ArchiveHash = Get-Digest $Archive
        $Expected = "$Root\安装 说明 🔍\安装 说明 🔍.txt"
        Invoke-QPack "--extract-subfolder" $Archive $Expected
        Test-Result "$Ext SHA-256 往返" ((Get-Digest $Expected) -eq $Hash -and (Get-Digest $Source) -eq $Hash) $Hash
        Test-Result "$Ext 保留源包" ((Get-Digest $Archive) -eq $ArchiveHash) $ArchiveHash

        $Parts = New-Item -ItemType Directory -Path "$Trial\分卷 $Ext"
        & $Engine a "-t$Ext" -v64k -mx=0 -y -- "$Parts\分卷.$Ext" $Source > "$Report-$Ext-split.log"
        $Second = "$Parts\分卷.$Ext.002"
        Test-Result "$Ext 生成分卷样本" ($LASTEXITCODE -eq 0 -and (Test-Path -LiteralPath $Second))
        $Extracted = "$Parts\安装 说明 🔍.txt"
        Invoke-QPack "--extract-here" $Second $Extracted
        Test-Result "$Ext 从第二卷解压 SHA-256" ((Get-Digest $Extracted) -eq $Hash) $Hash
    }
    if ($CoveSample) {
        $Root = New-Item -ItemType Directory -Path "$Trial\真实样本"
        $Copy = "$Root\CovePanel.zip"
        Copy-Item -LiteralPath $CoveSample -Destination $Copy
        $Folder = "$Root\CovePanel 2.2.74"
        Invoke-QPack "--extract-smart" $Copy "$Folder\安装与试用说明.txt"
        $Sums = Get-Content -LiteralPath "$Folder\SHA256SUMS.txt" -Encoding UTF8
        $Count = 0
        foreach ($Line in $Sums) {
            if ($Line -match '^([0-9a-fA-F]{64})\s+\*?([^/\\:]+)$') {
                $Digest = $Matches[1]
                $Name = $Matches[2]
                Test-Result "真实样本 SHA-256 $Name" ((Get-Digest "$Folder\$Name") -eq $Digest) $Digest
                $Count++
            }
        }
        Test-Result "真实样本校验文件" ($Count -eq 2)
        $Inner = (Get-ChildItem -LiteralPath $Folder -Filter '*.zip' | Select-Object -First 1).FullName
        & $Engine t -y -- $Inner > "$Report-nested.log"
        Test-Result "真实内层 ZIP 完整性" ($LASTEXITCODE -eq 0) (Get-Digest $Inner)
    }
} finally {
    foreach ($Key in $Saved.Keys) {
        [Environment]::SetEnvironmentVariable($Key,$Saved[$Key],"Process")
    }
    $After = Get-StoreState
    $Rows.Add([pscustomobject]@{Name="商店版包身份和状态不变";Status=$(if ($After -eq $Before) {"PASS"} else {"FAIL"});ElapsedMs=0;PeakWorkingSetBytes=0;Detail=$After})
    [pscustomobject]@{Architecture=$Arch;Source=$Package;Directory=$Trial;StoreBefore=$Before;StoreAfter=$After;Results=$Rows} |
        ConvertTo-Json -Depth 6 | Set-Content -LiteralPath "$Report.json" -Encoding UTF8
    if ($After -ne $Before) { throw "商店版状态变化，请检查报告" }
}
