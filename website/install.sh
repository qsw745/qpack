#!/usr/bin/env bash
set -euo pipefail

# QPack macOS 一键安装脚本
# 用法: curl -fsSL https://qisw.top/qpack/install.sh | bash
# 可通过环境变量 QPACK_BASE_URL 指定镜像/服务器地址

BASE_URL="${QPACK_BASE_URL:-https://qisw.top/qpack}"
BASE_URL="${BASE_URL%/}"
VERSION="${QPACK_VERSION:-0.2.1}"

if [[ "$(uname -s)" != Darwin ]]; then
  echo "错误：此脚本仅适用于 macOS。" >&2
  exit 1
fi

ARCH="$(uname -m)"
if [[ "$ARCH" == x86_64 ]] && [[ "$(sysctl -n hw.optional.arm64 2>/dev/null || true)" == 1 ]]; then
  ARCH=arm64
fi
case "$ARCH" in
  arm64|aarch64)
    DMG_NAME="QPack_${VERSION}_aarch64.dmg"
    ;;
  x86_64)
    DMG_NAME="QPack_${VERSION}_x64.dmg"
    ;;
  *)
    echo "错误：暂不支持当前 CPU 架构 ($ARCH)" >&2
    exit 1
    ;;
esac

DOWNLOAD_URL="${BASE_URL}/releases/${DMG_NAME}"
TMP_DIR="$(mktemp -d /tmp/qpack-install.XXXXXX)"
DMG_PATH="${TMP_DIR}/${DMG_NAME}"
MOUNT_POINT="${TMP_DIR}/mount"
MOUNTED=0
DEST="/Applications/QPack.app"
STAGING=""

cleanup() {
  if [[ -n "$STAGING" ]]; then
    if [[ -e "$STAGING/previous.app" && ! -e "$DEST" ]]; then
      mv "$STAGING/previous.app" "$DEST" || echo "请从 $STAGING/previous.app 恢复原版 QPack。" >&2
    fi
    if [[ ! -e "$STAGING/previous.app" ]]; then
      rm -rf "$STAGING"
    fi
  fi
  if [[ "$MOUNTED" == 1 ]]; then
    hdiutil detach "$MOUNT_POINT" -quiet >/dev/null 2>&1 || return 0
  fi
  rm -rf "$TMP_DIR"
}
trap cleanup EXIT

echo ">>> 正在下载 QPack v${VERSION} (${ARCH})..."
echo "    ${DOWNLOAD_URL}"
curl -fL --progress-bar "$DOWNLOAD_URL" -o "$DMG_PATH"

echo ">>> 正在挂载安装包..."
mkdir -p "$MOUNT_POINT"
hdiutil attach "$DMG_PATH" -nobrowse -readonly -mountpoint "$MOUNT_POINT" -quiet
MOUNTED=1

if [ ! -d "${MOUNT_POINT}/QPack.app" ]; then
  echo "错误：DMG 中未找到 QPack.app" >&2
  exit 1
fi

echo ">>> 正在安装到 $DEST..."
# 先在同一卷复制并校验新版本，失败时保留原应用。
STAGING="$(mktemp -d /Applications/.qpack-install.XXXXXX)"
ditto "$MOUNT_POINT/QPack.app" "$STAGING/QPack.app"
codesign --verify --deep --strict "$STAGING/QPack.app"
if [[ -e "$DEST" ]]; then
  mv "$DEST" "$STAGING/previous.app"
fi
mv "$STAGING/QPack.app" "$DEST"
rm -rf "$STAGING/previous.app"

# 刷新 macOS 文件关联缓存，确保访达「打开方式」立即显示 QPack
/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "$DEST" >/dev/null 2>&1 || true

echo ""
echo "✅ QPack v${VERSION} 安装完成！"
echo "   可在「应用程序」或聚焦搜索（⌘Space）中打开 QPack。"
echo "   若需立刻启动，请运行: open -a QPack"
