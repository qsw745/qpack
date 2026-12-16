# 在 Windows 环境下组装并打包 Microsoft Store 官方可上传的 .msix 包（含原生 Windows 11 一级右键菜单 COM 扩展、内置 7-Zip 引擎与多格式文件图标）
param(
    [string]$Version = "",
    [string]$OutDir = "dist-windows",
    [ValidateSet("x64", "arm64")]
    [string]$Architecture = "x64",
    [switch]$TargetSpecific
)

$ErrorActionPreference = "Stop"

$RootDir = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path
if (-not $Version) {
    $PkgJson = Get-Content (Join-Path $RootDir "package.json") -Raw -Encoding UTF8 | ConvertFrom-Json
    $Version = $PkgJson.version
}
# MSIX 版本号必须为 4 段（Major.Minor.Build.Revision）
$Version4 = if ($Version.Split(".").Count -eq 3) { "${Version}.0" } else { $Version }

# 使用 --target 交叉编译时，显式从对应架构目录读取，避免拾取旧版文件。
$Triple = if ($Architecture -eq "arm64") { "aarch64-pc-windows-msvc" } else { "x86_64-pc-windows-msvc" }
$Release = if ($TargetSpecific) { "target\$Triple\release" } else { "target\release" }
$ExePath = Join-Path $RootDir "src-tauri\$Release\qpack.exe"
$DllPath = Join-Path $RootDir "src-tauri\win-shell-ext\$Release\qpack_shell_ext.dll"
$IconsDir = Join-Path $RootDir "src-tauri\icons"
$FileIconsDir = Join-Path $IconsDir "file-types"
$WinBinariesDir = Join-Path $RootDir "src-tauri\binaries\windows\$Architecture"
$LicenseDir = Join-Path $RootDir "src-tauri\binaries\licenses"
$Engine = Join-Path $WinBinariesDir "7z.exe"
$EngineLib = Join-Path $WinBinariesDir "7z.dll"
$ManifestTemplate = Join-Path $RootDir "packaging\msix\AppxManifest.xml"

if (-not (Test-Path $ExePath)) { throw "未找到 $ExePath，请先执行 pnpm tauri build" }
if (-not (Test-Path $DllPath)) { throw "未找到 $DllPath，请先编译 src-tauri/win-shell-ext" }

# ARM64 的资源管理器需要本机架构的菜单扩展。打包前校验 PE 签名和 Machine。
$ExpectedMachine = if ($Architecture -eq "arm64") { 0xAA64 } else { 0x8664 }
foreach ($File in @($ExePath, $DllPath, $Engine, $EngineLib)) {
    if (-not (Test-Path -LiteralPath $File -PathType Leaf)) { throw "缺少必须打包的程序文件 $File" }
    $Reader = [System.IO.BinaryReader]::new([System.IO.File]::OpenRead($File))
    try {
        if ($Reader.ReadUInt16() -ne 0x5A4D) { throw "无效的 PE 文件 $File" }
        $Reader.BaseStream.Position = 0x3C
        $Reader.BaseStream.Position = $Reader.ReadUInt32()
        if ($Reader.ReadUInt32() -ne 0x4550 -or $Reader.ReadUInt16() -ne $ExpectedMachine) {
            throw "$File 与目标架构 $Architecture 不匹配"
        }
    } finally {
        $Reader.Dispose()
    }
}

$StageDir = Join-Path $RootDir "target-msix-layout\$Architecture"
if (Test-Path $StageDir) { Remove-Item -Recurse -Force $StageDir }
$AssetsDir = Join-Path $StageDir "Assets"
New-Item -ItemType Directory -Force -Path $AssetsDir | Out-Null

# 1. 复制主程序与 Windows 11 一级级联右键菜单 COM DLL
Copy-Item $ExePath (Join-Path $StageDir "qpack.exe")
Copy-Item $DllPath (Join-Path $StageDir "qpack_shell_ext.dll")

# 2. 确保命令行引擎、动态库与主程序均为目标架构，并随包提供第三方许可
$StageBinDir = Join-Path $StageDir "binaries"
New-Item -ItemType Directory -Force -Path $StageBinDir | Out-Null
Copy-Item -LiteralPath $Engine, $EngineLib -Destination $StageBinDir
foreach ($Notice in @("7-Zip.txt", "7-Zip-Sources.txt", "pdfjs\LICENSE")) {
    if (-not (Test-Path -LiteralPath (Join-Path $LicenseDir $Notice) -PathType Leaf)) {
        throw "缺少第三方许可证 $Notice"
    }
}
Copy-Item -LiteralPath $LicenseDir -Destination (Join-Path $StageDir "licenses") -Recurse

# 3. 复制多格式压缩包专属 .ico 图标
if (Test-Path $FileIconsDir) {
    $StageIconsDir = Join-Path $StageDir "icons\file-types"
    New-Item -ItemType Directory -Force -Path $StageIconsDir | Out-Null
    Copy-Item (Join-Path $FileIconsDir "*.ico") $StageIconsDir -ErrorAction SilentlyContinue
}

# 4. 复制微软商店规范图标资源
$LogoFiles = @(
    "StoreLogo.png",
    "Square44x44Logo.png",
    "Square71x71Logo.png",
    "Square150x150Logo.png",
    "Square310x310Logo.png"
)
foreach ($f in $LogoFiles) {
    $src = Join-Path $IconsDir $f
    if (Test-Path $src) {
        Copy-Item $src (Join-Path $AssetsDir $f)
    } else {
        Copy-Item (Join-Path $IconsDir "128x128.png") (Join-Path $AssetsDir $f)
    }
}

# 5. 渲染带 4 段版本号的 AppxManifest.xml
$ManifestContent = (Get-Content $ManifestTemplate -Raw -Encoding UTF8).Replace("__VERSION_4__", $Version4).Replace("__ARCH__", $Architecture)
[System.IO.File]::WriteAllText((Join-Path $StageDir "AppxManifest.xml"), $ManifestContent, [System.Text.UTF8Encoding]::new($false))

# 6. 查找 Windows SDK 自带的 makeappx.exe 并打包 .msix
$MakeAppx = Get-ChildItem "C:\Program Files (x86)\Windows Kits\10\bin\*\x64\makeappx.exe" -ErrorAction SilentlyContinue |
    Sort-Object FullName -Descending |
    Select-Object -First 1

if (-not $MakeAppx) {
    throw "未找到 Windows SDK makeappx.exe"
}

New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
$OutMsix = Join-Path (Resolve-Path -LiteralPath $OutDir).Path "QPack_${Version}_${Architecture}.msix"

Write-Host ">>> 使用 $($MakeAppx.FullName) 打包 MSIX: $OutMsix" -ForegroundColor Cyan
& $MakeAppx.FullName pack /d $StageDir /p $OutMsix /o
if ($LASTEXITCODE -ne 0) {
    throw "makeappx 打包失败，退出码: $LASTEXITCODE"
}

Write-Host "已生成未签名的本地测试安装包: $OutMsix" -ForegroundColor Green
