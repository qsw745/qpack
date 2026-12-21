#!/usr/bin/env bash
# 在本机直接复用已验证的 dist，构建两套 Windows 可执行文件。不签名、不发布。
set -euo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$root"
export PATH="/opt/homebrew/opt/llvm@21/bin:$PATH"
export CARGO_NET_OFFLINE=true
export COPYFILE_DISABLE=1
case "${1:-both}" in
  arm64) cpus=(aarch64) ;;
  x64) cpus=(x86_64) ;;
  both) cpus=(aarch64 x86_64) ;;
  *) echo '可选目标为 arm64、x64 或 both' >&2; exit 2 ;;
esac
if [[ ! -f dist/index.html || ! -x node_modules/.bin/tauri ]]; then
  echo "请先在本机安装锁定依赖并运行 pnpm build" >&2
  exit 1
fi
mkdir -p "$root/src-tauri/target"
stage="$(mktemp -d "$root/src-tauri/target/windows-src.XXXXXXXX")"
echo "保留本次构建源码快照 $stage"
# 两个架构使用同一份源码和静态文件，避免编译期间重建 dist 或改写主工作区生成文件。
tar --exclude=target --exclude=.DS_Store -cf - package.json pnpm-lock.yaml dist \
  src-tauri/{Cargo.*,Info.plist,build.rs,tauri*.json,binaries,src,capabilities,icons,installer,win-shell-ext} \
  packaging/msix | tar -xf - -C "$stage"
ln -s "$root/node_modules" "$stage/node_modules"
cd "$stage"
source packaging/msix/windows-clang.sh
for cpu in "${cpus[@]}"; do
  triple="$cpu-pc-windows-msvc"
  arch=x64
  if [[ "$cpu" == aarch64 ]]; then arch=arm64; fi
  config="$(node -e '
    const cfg = process.argv[1] === "arm64" ? require("./src-tauri/tauri.windows.arm64.conf.json") : {};
    cfg.build = {beforeBuildCommand: null};
    console.log(JSON.stringify(cfg))
  ' "$arch")"
  echo "构建 $triple 主程序和资源"
  export CARGO_TARGET_DIR="${QPACK_WINDOWS_CACHE:-$root/src-tauri/target}"
  node_modules/.bin/tauri build --no-bundle --no-sign --runner cargo-xwin --target "$triple" \
    --config "$config" -- --offline --locked
  release="$CARGO_TARGET_DIR/$triple/release"
  for engine in 7z.exe 7z.dll; do
    cmp "src-tauri/binaries/windows/$arch/$engine" "$release/binaries/$engine"
  done
  test -f "$release/licenses/7-Zip.txt"
  test -f "$release/licenses/pdfjs/LICENSE"
  if [[ "$CARGO_TARGET_DIR" != "$root/src-tauri/target" ]]; then
    dest="$root/src-tauri/target/$triple/release"
    mkdir -p "$dest"
    cp -R "$release/qpack.exe" "$release/binaries" "$release/licenses" "$dest/"
  fi
  echo "构建 $triple 右键扩展"
  export CARGO_TARGET_DIR="$root/src-tauri/win-shell-ext/target"
  cargo xwin build --release --offline --locked --target "$triple" \
    --manifest-path src-tauri/win-shell-ext/Cargo.toml
  shasum -a 256 "$release/qpack.exe" "$CARGO_TARGET_DIR/$triple/release/qpack_shell_ext.dll"
done
