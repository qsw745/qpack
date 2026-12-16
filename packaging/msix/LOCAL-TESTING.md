# Windows 本地验收

在项目根目录运行。构建和测试均无需上传文件。

1. 在 Mac 上准备已锁定的前端依赖、Rust Windows MSVC 两个目标、cargo-xwin、LLVM 21 与本机 Windows SDK 缓存。运行 `pnpm build` 后执行 `packaging/msix/build-windows-local.sh`。脚本使用本机的 dist 快照，离线生成 ARM64 和 x64 主程序及菜单扩展，逐个核对 7-Zip 引擎与许可证。快照留在 `src-tauri/target/windows-src.*`，供排查构建差异。
2. 使用其他 Tauri 构建命令时，ARM64 需要传入 `--config src-tauri/tauri.windows.arm64.conf.json`。x64 默认使用 `tauri.windows.conf.json`。单独运行 `python3 packaging/msix/check_package.py` 可核对两端关联清单和引擎来源。
3. 将当前版本的 package.json、packaging/msix、src-tauri/icons、src-tauri/binaries、两套主程序和菜单 DLL 按项目原目录结构复制到 Windows 本地目录。在有 Windows SDK 的 PowerShell 里运行以下命令。测试脚本会新建自己的输出目录。请保持 `dist-windows` 仅用于本轮产物，打包脚本会覆盖同名包。

```powershell
.\packaging\msix\test-machine-validation.ps1
foreach ($arch in 'arm64','x64') {
    .\packaging\msix\build-msix.ps1 -Architecture $arch -TargetSpecific
}
```

4. 将两个未签名 MSIX 放回 Mac 的同一个目录，执行 `python3 packaging/msix/check_package.py --packages 该目录`。这一步核对包内字节和当前构建产物、各 PE 架构、身份、菜单、关联清单、图标与许可证。
5. 在 Windows 11 ARM64 本机的 PowerShell 里解包运行，不注册、不安装、不切换商店版本。可选参数 `-CoveSample` 指向 CovePanel 2.2.74 完整安装包，追加真实样本的智能解压、校验和与内层 ZIP 测试。

```powershell
Get-ChildItem .\dist-windows\QPack_0.2.0_*.msix | ForEach-Object {
    .\packaging\msix\test-isolated.ps1 -Package $_.FullName -ResultsDir .\test-results
}
```

`isolated-*.json` 记录每次启动至进程结束的墙钟时间、主进程峰值工作集、输出哈希、商店包身份与状态，以及独立工作目录。耗时包含 WebView2 启动和进度窗口关闭，工作集不包含 WebView2、7-Zip 子进程。x64 在 ARM64 虚拟机中使用模拟执行。隔离包不验证安装后的真实 Explorer 一级菜单展示或默认文件关联切换。这两项需要单独的安装环境。

复测双架构 Rust 测试时，可在本机 Windows 原生工具链运行 `cargo test --locked --offline --manifest-path src-tauri/Cargo.toml --lib --target <目标三元组>`。ARM64 需额外安装 clang 编译 ring。也可以在 Mac 的源码快照目录加载 `source packaging/msix/windows-clang.sh` 后执行 `cargo xwin test --locked --offline --manifest-path src-tauri/Cargo.toml --lib --target <目标三元组> --no-run`，拷贝生成的测试程序至 Windows 隔离目录，并将对应架构的 7z.exe 与 7z.dll 放入测试程序旁的 binaries 目录。使用 `--test-threads 2` 运行常规用例，设置环境变量 `QPACK_FORMAT_FIXTURES` 和 `QPACK_COVEPANEL_ZIP` 后再追加 `archive::format_fixtures --ignored --test-threads 1` 运行样本回归。
