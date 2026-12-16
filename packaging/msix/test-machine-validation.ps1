# 混入错误架构的 PE 文件，确认打包脚本在创建布局前拒绝。
$ErrorActionPreference = "Stop"
$Root = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path
$Sandbox = Join-Path $env:TEMP ("QPack-arch-" + [guid]::NewGuid())
try {
    New-Item -ItemType Directory -Path "$Sandbox\packaging\msix","$Sandbox\src-tauri\target\release",
        "$Sandbox\src-tauri\win-shell-ext\target\release" | Out-Null
    Copy-Item "$PSScriptRoot\build-msix.ps1" "$Sandbox\packaging\msix\"
    foreach ($Arch in "arm64","x64") {
        $Wrong = if ($Arch -eq "arm64") {"x64"} else {"arm64"}
        New-Item -ItemType Directory -Path "$Sandbox\src-tauri\binaries\windows\$Arch" | Out-Null
        $Paths = @("target\release\qpack.exe", "win-shell-ext\target\release\qpack_shell_ext.dll",
            "binaries\windows\$Arch\7z.exe", "binaries\windows\$Arch\7z.dll")
        foreach ($File in $Paths) {
            # 这里只检查 PE Machine 字段，全部样本都通过复制内置引擎创建。
            foreach ($Key in $Paths) {
                $Source = if ($File -eq $Key) { $Wrong } else { $Arch }
                $Ext = [IO.Path]::GetExtension($Key)
                Copy-Item "$Root\src-tauri\binaries\windows\$Source\7z$Ext" "$Sandbox\src-tauri\$Key" -Force
            }
            $Failure = ""
            try {
                & "$Sandbox\packaging\msix\build-msix.ps1" -Version 0.0.0 -Architecture $Arch -OutDir "$Sandbox\out"
            } catch { $Failure = $_.Exception.Message }
            if ($Failure -notlike "*$File*不匹配*") { throw "预期拒绝 $File，实际结果 $Failure" }
            Write-Output "PASS $Arch 拒绝混用 $Wrong $File"
        }
    }
} finally {
    if (Test-Path -LiteralPath $Sandbox) { Remove-Item -LiteralPath $Sandbox -Force -Recurse }
}
