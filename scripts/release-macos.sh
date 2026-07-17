#!/usr/bin/env bash
# macOS 发布：签名 + 公证 + staple 的 DMG（arm64-only）。
#
# 账号未激活时先跑 `./scripts/release-macos.sh --dry-run` 检查脚手架；
# 凭证就位后去掉 --dry-run 即出货。
#
# ⚠️ 设计取舍：缺凭证时**明确拒绝**，不静默退化成 ad-hoc 签名。
# 前身（MarkdownToPDF）就是 ad-hoc 签名 + `codesign ... || true`，签名失败照样打印
# 「✓ 打包完成」，结果分发出去被 Gatekeeper 拦、用户根本打不开。宁可不出货，
# 也不要出一个「看起来成功了但用户打不开」的 DMG。
set -euo pipefail
cd "$(dirname "$0")/.."

DRY_RUN=false
[[ "${1:-}" == "--dry-run" ]] && DRY_RUN=true

TARGET="aarch64-apple-darwin"   # v1 arm64-only：手上没有 Intel Mac，不发未经验证的切片

echo "==> 检查签名凭证"
missing=()
if [[ -z "${APPLE_SIGNING_IDENTITY:-}" && -z "${APPLE_CERTIFICATE:-}" ]]; then
  missing+=("APPLE_SIGNING_IDENTITY（本地钥匙串条目名）或 APPLE_CERTIFICATE + APPLE_CERTIFICATE_PASSWORD（CI，base64 的 .p12）")
fi

echo "==> 检查公证凭证（二选一）"
has_appleid=false; has_apikey=false
[[ -n "${APPLE_ID:-}" && -n "${APPLE_PASSWORD:-}" && -n "${APPLE_TEAM_ID:-}" ]] && has_appleid=true
[[ -n "${APPLE_API_ISSUER:-}" && -n "${APPLE_API_KEY:-}" && -n "${APPLE_API_KEY_PATH:-}" ]] && has_apikey=true
if ! $has_appleid && ! $has_apikey; then
  missing+=("APPLE_ID + APPLE_PASSWORD（app 专用密码，不是账号密码）+ APPLE_TEAM_ID，或 APPLE_API_ISSUER + APPLE_API_KEY + APPLE_API_KEY_PATH")
fi

if (( ${#missing[@]} > 0 )); then
  echo
  echo "缺少凭证："
  for m in "${missing[@]}"; do echo "  · $m"; done
  echo
  echo "证书类型必须是 **Developer ID Application**（App Store 外分发用），"
  echo "不是 Apple Distribution（那是上架 App Store 的）。"
  echo
  if $DRY_RUN; then
    echo "[dry-run] 脚手架检查到此为止；凭证就位后去掉 --dry-run 即可出货。"
    exit 0
  fi
  echo "拒绝出货 —— 不生成用户打不开的 DMG。要检查脚手架请加 --dry-run。"
  exit 1
fi

if $DRY_RUN; then
  echo "[dry-run] 凭证齐全，但 --dry-run 不实际构建。"
  exit 0
fi

echo "==> 发布前必跑：干净机器测试（「零环境」不是空话）"
./scripts/clean-machine-test.sh

echo "==> 构建 + 签名 + 公证 + staple（$TARGET）"
# 凭证就位时 tauri build 会自动完成公证与 staple
npm run tauri build -- --target "$TARGET"

DMG=$(find src-tauri/target/"$TARGET"/release/bundle/dmg -name '*.dmg' | head -1)
[[ -n "$DMG" ]] || { echo "✗ 没找到 DMG"; exit 1; }

echo "==> 验证产物"
echo "--- 签名 ---"
codesign --verify --deep --strict --verbose=2 "$DMG" 2>&1 | tail -3
echo "--- Gatekeeper 评估（必须是 accepted）---"
spctl -a -t open --context context:primary-signature -vv "$DMG" 2>&1 | tail -2
echo "--- staple 是否贴上（决定离线也能双击打开）---"
xcrun stapler validate "$DMG" 2>&1 | tail -1

echo
echo "✓ 出货: $DMG"
echo "  剩最后一步（人工）：拿到一台干净 mac 上双击这个 DMG，拖进 Applications，双击打开，"
echo "  确认无 Gatekeeper 拦截、能粘 md → 看预览 → 导出 PDF。"
