#!/bin/bash
# 在 macOS 上为指定 CPU 构建一个可拖入“应用程序”的 DMG。
set -euo pipefail
cd "$(dirname "$0")/../.."
[[ $(uname -s) == Darwin ]] || { echo "请在 macOS 上打包。" >&2; exit 1; }

case ${1:-$(uname -m)} in
    arm64)      arch=arm64; cpu=arm64;  target=aarch64-apple-darwin ;;
    x64|x86_64) arch=x64;   cpu=x86_64; target=x86_64-apple-darwin ;;
    *) echo "用法: bash packaging/macos/package.sh [arm64|x64] [--native-only]" >&2; exit 2 ;;
esac
[[ $# -le 2 ]] || exit 2
case ${2:-} in
    "")            features=(--features legacy-js); suffix="" ;;
    --native-only) features=(--no-default-features); suffix="-native" ;;
    --legacy-js) features=(--features legacy-js); suffix="-legacy-js" ;;
    *) echo "未知参数 $2" >&2; exit 2 ;;
esac

# 与 Windows 安装包及发布 Tag 同用根清单中的版本。
version=$(awk -F'"' '/^version[[:space:]]*=/ {print $2; exit}' Cargo.toml)
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "Cargo.toml 需要 x.y.z 版本号。" >&2; exit 1; }
MACOSX_DEPLOYMENT_TARGET=$(plutil -extract LSMinimumSystemVersion raw -o - packaging/macos/Info.plist)
export MACOSX_DEPLOYMENT_TARGET
out=target/packed/dist
name="RTools-$version-macos-$arch$suffix.dmg"

# 暂存目录独立于输出，保证不会意外打入同目录的其他架构或旧版本。
mkdir -p "$out"
work=$(mktemp -d "target/packed/macos-$arch.XXXXXXXX")
trap 'wait; rm -rf "$work"' EXIT

# Python 环境和访达背景不依赖可执行文件，趁 Cargo 编译时准备好。
(
    python3 -m venv "$work/venv"
    "$work/venv/bin/python" -m pip install --disable-pip-version-check --only-binary=:all: \
        --require-hashes -r packaging/macos/requirements.txt
    xcrun swift packaging/macos/background.swift "$work"
) &
prepare_pid=$!
cargo build --locked --release -p rtools --target "$target" --target-dir target/packed "${features[@]}"
wait "$prepare_pid"

app="$work/RTools.app"
contents="$app/Contents"
exe="$contents/MacOS/rtools"
mkdir -p "$contents/MacOS" "$contents/Resources"
install -m 755 "target/packed/$target/release/rtools" "$exe"
[[ $(lipo -archs "$exe") == "$cpu" ]] || { echo "二进制架构与 $arch 不符。" >&2; exit 1; }
cp assets/RTools.icns "$contents/Resources/"
cp packaging/macos/Info.plist "$contents/Info.plist"
plutil -insert CFBundleShortVersionString -string "$version" "$contents/Info.plist"
plutil -insert CFBundleVersion -string "$version" "$contents/Info.plist"
plutil -lint "$contents/Info.plist"
# 保留编译器生成的程序，发布流程不执行签名或公证。
cmp "target/packed/$target/release/rtools" "$exe"
resources="$contents/Resources"
python3 packaging/macos/localize.py "$contents"
plutil -lint "$resources"/*.lproj/InfoPlist.strings
cp LICENSE assets/tools/PHOSPHOR-LICENSE.txt README.md "$resources/"
mkdir -p "$resources/examples/ascii-uppercase"
cp crates/wasm/examples/ascii-uppercase/plugin.{json,wasm} "$resources/examples/ascii-uppercase/"

# 直接写入访达布局，CI 无需启动访达或请求自动化权限。
"$work/venv/bin/dmgbuild" -s packaging/macos/dmg-settings.py \
    -D app="$app" -D background="$work/background.png" "RTools" "$work/$name"
hdiutil verify "$work/$name"
(cd "$work" && shasum -a 256 "$name" > "$name.sha256")
mv "$work/$name" "$work/$name.sha256" "$out/"
echo "已生成 $out/$name 和校验文件。"
