# QPack Windows 一键安装脚本 (PowerShell)
# 用法: Invoke-RestMethod https://qisw.top/qpack/install.ps1 | Invoke-Expression
# 可通过环境变量 $env:QPACK_BASE_URL 指定服务器地址

$ErrorActionPreference = "Stop"

$BaseUrl = if ($env:QPACK_BASE_URL) { $env:QPACK_BASE_URL.TrimEnd("/") } else { "https://qisw.top/qpack" }
$ReleaseVersion = "0.2.2"
$ReleaseSha256 = "d6fd8dddefa06ab06be2cb14d1430df0322e6c49cbcdee7cf77c238d2f72a001"
$Version = if ($env:QPACK_VERSION) { $env:QPACK_VERSION } else { $ReleaseVersion }
$InstallerName = "QPack_${Version}_x64-setup.exe"
$DownloadUrl = "${BaseUrl}/releases/${InstallerName}"
$TempDir = Join-Path $env:TEMP "QPack-$([Guid]::NewGuid())"
$TempFile = Join-Path $TempDir $InstallerName

Write-Host ">>> 正在下载 QPack v${Version} (Windows x64)..." -ForegroundColor Cyan
Write-Host "    $DownloadUrl" -ForegroundColor DarkGray

New-Item -ItemType Directory -Path $TempDir | Out-Null
try {
    Invoke-WebRequest -Uri $DownloadUrl -OutFile $TempFile -UseBasicParsing
    if ($Version -eq $ReleaseVersion) {
        $ActualSha256 = (Get-FileHash -Algorithm SHA256 -LiteralPath $TempFile).Hash
        if ($ActualSha256 -ne $ReleaseSha256) {
            throw "QPack v${Version} 安装包 SHA-256 校验失败，已取消安装。"
        }
    }

    Write-Host ">>> 正在静默安装 QPack..." -ForegroundColor Cyan
    $proc = Start-Process -FilePath $TempFile -ArgumentList "/S" -Wait -PassThru
    if ($proc.ExitCode -ne 0) {
        throw "安装程序返回异常退出码：$($proc.ExitCode)"
    }
} finally {
    Remove-Item -LiteralPath $TempDir -Recurse -Force -ErrorAction SilentlyContinue
}

Write-Host ""
Write-Host "✅ QPack v${Version} 安装完成！" -ForegroundColor Green
Write-Host "   现在可以在开始菜单或桌面快捷方式中启动 QPack。" -ForegroundColor Gray
