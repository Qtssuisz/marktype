#!/usr/bin/env bash
# 干净机器收件人测试：验证「零环境、下载即用」不是空话。
#
# 这个测试抓住过一个真实的发布阻塞 bug：vendor 包用 env!("CARGO_MANIFEST_DIR") 解析，
# 把构建机的绝对路径烤进了产物，收件人机器上每次渲染都报
# "file not found (searched at /Users/<构建者>/...)" —— app 完全是死的。
# 这个 bug 在开发机上永远碰不到（路径就在那儿）。发布前必跑。
set -euo pipefail
cd "$(dirname "$0")/.."

BIN=src-tauri/target/release/examples/smoke
cargo build --manifest-path src-tauri/Cargo.toml --release --example smoke -q

echo "==> 基线（完整环境）"
$BIN | head -2

echo "==> 模拟收件人机器：vendor 不存在 + 无 typst 缓存 + PATH 里没有 pandoc/typst/xelatex"
mv src-tauri/vendor /tmp/mt-vendor-$$
[ -d ~/Library/Caches/typst ] && mv ~/Library/Caches/typst /tmp/mt-tc-$$ || true
restore() {
  mv /tmp/mt-vendor-$$ src-tauri/vendor 2>/dev/null || true
  [ -d /tmp/mt-tc-$$ ] && mv /tmp/mt-tc-$$ ~/Library/Caches/typst || true
}
trap restore EXIT
env -i PATH=/usr/bin:/bin HOME=/tmp/mt-fakehome-$$ $BIN | head -2

echo "==> 动态库依赖（不能出现 /opt/homebrew 等非系统路径）"
otool -L src-tauri/target/release/marktype | tail -n +2 | awk '{print $1}' \
  | grep -v '^/usr/lib/' | grep -v '^/System/' && { echo "✗ 有非系统依赖"; exit 1; } || echo "  ✓ 全部系统库"
echo "✓ 干净机器测试通过"
