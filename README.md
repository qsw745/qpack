# QPack

极简、高性能、小体积的跨平台（macOS & Windows）解压缩软件，基于 **Tauri 2 + Rust + React + TypeScript + Tailwind CSS** 构建。

## 核心特性

- **包内预览**。双击、点击眼睛或选中文件后按空格。方向键切换文件，Esc 关闭。文本支持切换编码，图片支持缩放、原始尺寸和适应窗口，PDF.js 的工作线程、字形映射和解码器随应用提供。普通预览上限 16 MiB，文本展示前 512 KiB，PDF 上限 64 MiB。
- **嵌套浏览**。可继续打开 ZIP、7z、RAR、TAR，最多向内三层，每层限 512 MiB，同一会话累计 1 GiB。可以搜索、提取选中内容及通过面包屑返回。临时副本随会话释放，单独提取时从最外层包的目录开始选择。
- **任务管理**。拖入多个压缩包后，可分别解压、解压至同一文件夹、合并压缩或测试完整性。按顺序执行，失败项可重试，密码不写入历史记录。单个任务的暂停能力随引擎和处理阶段变化。
- **文件保护**。新内容先写入目标卷上的临时目录。失败或取消时撤销本次提交，恢复失败的备份保留在临时目录的 `backups` 下。原包回收需在提取时主动勾选，仅完整解压且无跳过、无失败时有效。批量、分卷、内层和部分提取均保留源包。
- **分卷和校验**。支持创建 `.zip.001` 和 `.7z.001`，读取编号分卷、传统 ZIP 分卷和 RAR 分卷。请把同组分卷放到同一目录。分卷或替换旧包时自动校验，普通压缩可以自行勾选。完整性测试按格式读取内容并检查可用的校验数据，普通 TAR 没有逐文件内容校验码。
- **兼容性**。Rust 引擎处理 ZIP、7z、TAR、GZ、BZ2、XZ、ZST 和多种 TAR 压缩流。内置 7-Zip 补充 RAR、RAR5、ISO、CAB 等格式。macOS 可创建和读取 DMG。文件名支持自动识别及手动切换编码。

## 本地开发

```bash
# 安装前端依赖
pnpm install --frozen-lockfile

# 启动桌面端开发模式
pnpm tauri dev
```

## 测试与构建

```bash
# Node 22.18 或更新版本，直接运行 TypeScript 辅助函数测试
node --test tests/*.test.mjs

# 独立 React 测试目录使用 jsdom，模拟 Tauri 通信
npm ci --prefix tests/react --ignore-scripts --no-audit --no-fund
npm test --prefix tests/react
pnpm build
cargo test --locked --manifest-path src-tauri/Cargo.toml

# 本机真实样本，两个环境变量分别指向格式样本目录和 CovePanel 完整安装包
QPACK_FORMAT_FIXTURES=/path/to/samples QPACK_COVEPANEL_ZIP=/path/to/CovePanel.zip \
  cargo test --locked --manifest-path src-tauri/Cargo.toml --lib archive::format_fixtures -- --include-ignored --test-threads=1

# 大容量测试需预留足够磁盘空间，逐项执行
cargo test --locked --release --manifest-path src-tauri/Cargo.toml --lib archive::reliability_tests::stress_ -- --ignored --test-threads=1 --show-output

# 本地 Mac 应用，不生成更新包
pnpm tauri build --bundles app --config '{"bundle":{"createUpdaterArtifacts":false}}'
python3 scripts/test-macos-local.py src-tauri/target/release/bundle/macos/QPack.app
```

上述测试使用独立的临时文件，不向外发送样本。脚本还接受 `--cove` 参数，传入完整安装包路径后会额外复查说明文件、两项 SHA-256 和内层 46 个条目。

### macOS 访达快速操作

在 QPack 偏好设置中安装访达菜单后，可在 `~/Library/Services` 中检查五份工作流，分别对应智能解压、压缩为 ZIP、压缩为 7Z、高级压缩和测试压缩包。设置页的安装状态只反映工作流文件是否存在。

右击 ZIP，在「快速操作」子菜单中查找「使用 QPack 测试压缩包」。如果只显示「自定义…」，请检查系统里的访达扩展开关。在 macOS 27.3 上打开「系统设置 → 通用 → 登录项与扩展」，在「扩展」部分选「按类别」，点击「访达」旁的详情按钮。开启需要的「使用 QPack」项目，点击「完成」。回到访达重新打开右键菜单即可，无需更改默认打开方式。

选择「智能解压」时，若目标位置已有同名文件，可点「跳过已有文件」。独立窗口和应用内进度窗都会区分「已全部跳过」和「部分解压」，显示实际写入量、跳过数和冲突数。只要有文件被跳过就会保留原压缩包。耗时按引擎实际执行时间计算，不包含等待选择的时间。

验收时分别核对工作流文件、系统开关、菜单显示和实际执行。可选中测试 ZIP 后运行「使用 QPack 测试压缩包」，核实打开的文件名与完整性测试结果。也可在 QPack 内打开压缩包并点「测试」。

### Windows 11 右键菜单与商店包

商店版在首层菜单注册一个 QPack 入口，普通文件和文件夹显示压缩操作，全部选中压缩包时显示解压操作。经典菜单可从「显示更多选项」进入，离线安装包使用此入口。

商店发布需同时提供 x64 和 ARM64 两个 MSIX。请在本地 Windows 开发机或虚拟机安装两种架构的 MSVC 工具、Windows SDK 和 Rust 目标后，在仓库根目录运行以下 PowerShell 命令。主程序和菜单 DLL 必须匹配目标架构。

```powershell
$ErrorActionPreference = "Stop"
foreach ($arch in @("x64", "arm64")) {
    $target = if ($arch -eq "arm64") { "aarch64-pc-windows-msvc" } else { "x86_64-pc-windows-msvc" }
    $config = if ($arch -eq "arm64") { @("--config", "src-tauri/tauri.windows.arm64.conf.json") } else { @() }
    pnpm tauri build --no-bundle --target $target @config
    if ($LASTEXITCODE) { throw "主程序构建失败 $arch" }
    cargo build --locked --release --manifest-path src-tauri/win-shell-ext/Cargo.toml --target $target
    if ($LASTEXITCODE) { throw "菜单扩展构建失败 $arch" }
    .\packaging\msix\build-msix.ps1 -Architecture $arch -TargetSpecific
}
```

打包后请在对应架构上运行 `cargo test --locked --manifest-path src-tauri/win-shell-ext/Cargo.toml`，安装测试包后新开资源管理器窗口，依次右击 ZIP、普通文件和文件夹，确认展开 QPack 后直接显示可执行操作。

保留已有商店版时，使用[Windows 本地隔离测试流程](packaging/msix/LOCAL-TESTING.md)，不要注册测试包。该流程包含两种架构的本机编译、打包、菜单和资源检查，以及通过命令行入口完成文件往返验证。

## 内置引擎及许可证

两端成品均带有匹配平台的 7-Zip 引擎。许可证、源码出处与 PDF.js 字体、映射和解码器授权见 [binaries/licenses](src-tauri/binaries/licenses)。Windows 版本的 `7z.exe` 和 `7z.dll` 必须来自同一个架构目录。

## 正式版下载与签名

从[官网](https://qisw.top/qpack/)或 [GitHub Releases](https://github.com/qsw745/qpack/releases/latest) 下载安装包。macOS 支持 Apple Silicon 和 Intel。Windows 可从 [Microsoft Store](https://apps.microsoft.com/detail/9NHLSGG1BZMZ) 安装，商店按独立审核流程更新。

项目按 [MIT License](./LICENSE) 开源。0.2.0 的 macOS 应用和磁盘映像经过 Developer ID 签名与 Apple 公证。Windows 独立安装包未做 Authenticode 签名。应用内更新使用独立的数字签名，详见[代码签名说明](./CODE_SIGNING.md)。
