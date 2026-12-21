# 代码签名政策（Code Signing Policy）

QPack 0.2.1 的 macOS 应用、磁盘映像和 Windows 安装包由维护者在本地构建。Windows 商店分发由 Microsoft Store 审核和签名，本版独立 EXE 与 MSI 未使用 Authenticode 签名。此前的 SignPath 工作流未用于本版。

## 成员与权限角色（Team Roles）
- **Authors / Committers（代码提交者）**：QPack 仓库维护者及公开 Pull Request 贡献者（所有代码变更公开透明可审计）。
- **维护者**负责核对构建内容、软件包身份、平台架构、数字签名和发布后的下载文件。

## 构建与签名流程

1. 正式版本在本机构建，保留上一版本以便回滚。发布标签不会自动启动 GitHub Actions。
2. macOS 内置 7-Zip 与主程序使用 Developer ID 和强化运行时签名。应用公证通过后附加票据，再打包 Homebrew ZIP 和应用内更新包。DMG 另行签名、公证并附加票据。
3. Windows 的 ARM64 与 x64 MSIX 用于商店认证。独立下载安装包可使用 GitHub 发布页的 SHA256SUMS.txt 核对。安装程序若提示未知发布者，可选择微软商店版本。
4. 自动更新清单 latest.json 的每项签名对应最终下载文件。通过 Tauri 签名并使用应用内置公钥复验。此签名用于更新包完整性校验，不能替代 Windows 发布者签名。商店版由商店管理更新。

## 隐私声明（Privacy Policy）
QPack 为纯本地运行的桌面解压缩工具，不收集、不上传任何用户文件数据或个人隐私信息。应用内自动更新功能仅向配置的公开更新清单地址发起版本检查请求。

## 本地生成更新清单

使用项目版本号和发布文件名，为两个架构的 Mac 更新包、Windows x64 EXE 和 MSI 分别运行 `pnpm tauri signer sign --app-version <版本> <文件>`。把产物与同名 .sig 放在同一目录，安装 minisign 后运行 `pnpm gen:latest --dir <成品目录> --notes "更新内容"`。脚本会核对签名与版本，然后写入该目录的 latest.json。官网安装脚本和 Homebrew 的哈希需另行核对。
