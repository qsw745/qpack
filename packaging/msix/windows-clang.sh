# 仅在此构建副本中适配 ring 的 ARM64 编译。cargo-xwin 使用 clang-cl 的
# /imsvc SDK 选项，而 ring 在 ARM64 强制切换到 clang，需使用 -isystem。
export QPACK_CLANG_PATH="$(command -v clang)"
mkdir -p "$PWD/.windows-compiler"
cat > "$PWD/.windows-compiler/clang" <<'COMPILER'
#!/usr/bin/env bash
args=()
for arg in "$@"; do
  if [[ "$arg" == /imsvc ]]; then arg=-isystem; fi
  args+=("$arg")
done
exec "$QPACK_CLANG_PATH" "${args[@]}"
COMPILER
chmod +x "$PWD/.windows-compiler/clang"
export PATH="$PWD/.windows-compiler:$PATH"
