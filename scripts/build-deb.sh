#!/bin/sh
# 构建 cosmic-clipboard 的 deb 包，产物在 dist/cosmic-clipboard_<版本>_<架构>.deb
set -e

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

APP_ID=io.github.bym.CosmicClipboard
SERVICE=cosmic-clipboard-watch.service

usage() {
    echo "用法: build-deb.sh [--no-build]"
    echo "  --no-build  跳过 cargo build --release，直接使用已有产物"
}

build=1
for arg in "$@"; do
    case "$arg" in
        --no-build) build=0 ;;
        -h|--help) usage; exit 0 ;;
        *) echo "未知参数: $arg" >&2; usage >&2; exit 1 ;;
    esac
done

VERSION="$(awk '/^\[package\]/{f=1;next} /^\[/{f=0} f && /^version[[:space:]]*=/{gsub(/"/,"",$3); print $3; exit}' Cargo.toml)"
if [ -z "$VERSION" ]; then
    echo "无法从 Cargo.toml 读取版本号" >&2
    exit 1
fi
ARCH="$(dpkg --print-architecture 2>/dev/null || echo amd64)"

if [ "$build" = 1 ]; then
    cargo build --release
fi

BIN="$ROOT/target/release/cosmic-clipboard"
if [ ! -x "$BIN" ]; then
    echo "找不到 $BIN，请去掉 --no-build 重新运行" >&2
    exit 1
fi

PKG="cosmic-clipboard_${VERSION}_${ARCH}"
STAGE="$ROOT/target/deb/$PKG"
OUT="$ROOT/dist/$PKG.deb"
rm -rf "$STAGE"
mkdir -p "$STAGE/DEBIAN" "$ROOT/dist"

install -Dm755 "$BIN" "$STAGE/usr/bin/cosmic-clipboard"
install -Dm755 "$ROOT/scripts/clipctl" "$STAGE/usr/bin/clipctl"
install -Dm644 "$ROOT/desktop/$APP_ID.desktop" "$STAGE/usr/share/applications/$APP_ID.desktop"
install -Dm644 "$ROOT/data/icons/$APP_ID.svg" \
    "$STAGE/usr/share/icons/hicolor/scalable/apps/$APP_ID.svg"

# deb 装在 /usr/bin，单元里的 ExecStart 要跟着改；源码安装用的仍是 scripts/ 下那份。
mkdir -p "$STAGE/usr/lib/systemd/user/default.target.wants"
sed "s|^ExecStart=.*|ExecStart=/usr/bin/cosmic-clipboard --daemon|" \
    "$ROOT/scripts/$SERVICE" > "$STAGE/usr/lib/systemd/user/$SERVICE"
chmod 644 "$STAGE/usr/lib/systemd/user/$SERVICE"
# 带上 default.target.wants 链接，监听服务随登录自启，不用手动 enable。
ln -s "../$SERVICE" "$STAGE/usr/lib/systemd/user/default.target.wants/$SERVICE"

install -Dm644 "$ROOT/README.md" "$STAGE/usr/share/doc/cosmic-clipboard/README.md"
install -Dm644 "$ROOT/packaging/debian/copyright" "$STAGE/usr/share/doc/cosmic-clipboard/copyright"
if [ -f "$ROOT/CHANGELOG.md" ]; then
    gzip -9nc "$ROOT/CHANGELOG.md" > "$STAGE/usr/share/doc/cosmic-clipboard/changelog.Debian.gz"
fi

install -m755 "$ROOT/packaging/debian/postinst" "$STAGE/DEBIAN/postinst"
install -m755 "$ROOT/packaging/debian/prerm" "$STAGE/DEBIAN/prerm"

size="$(du -ks "$STAGE" | cut -f1)"
{
    sed -e "s|^Version:.*|Version: $VERSION|" \
        -e "s|^Architecture:.*|Architecture: $ARCH|" \
        "$ROOT/packaging/debian/control"
    printf 'Installed-Size: %s\n' "$size"
} > "$STAGE/DEBIAN/control"

dpkg-deb --root-owner-group --build "$STAGE" "$OUT"
rm -rf "$STAGE"

echo "已生成: $OUT"
