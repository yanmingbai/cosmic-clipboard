#!/bin/sh
# 安装 cosmic-clipboard：可执行文件、管理命令、systemd 用户服务、桌面入口与图标，并可绑定 Super+V。
set -e

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
PREFIX="${PREFIX:-$HOME/.local}"
APP_ID=io.github.bym.CosmicClipboard
SERVICE=cosmic-clipboard-watch.service
SHORTCUTS="$HOME/.config/cosmic/com.system76.CosmicSettings.Shortcuts/v1/custom"

build=1
shortcut=1
system=0
for arg in "$@"; do
    case "$arg" in
        --no-build) build=0 ;;
        --no-shortcut) shortcut=0 ;;
        --system) system=1 ;;
        -h|--help)
            echo "用法: install.sh [--no-build] [--no-shortcut] [--system]"
            echo "  --no-build     跳过 cargo build --release，直接使用已有产物"
            echo "  --no-shortcut  不修改 COSMIC 自定义快捷键"
            echo "  --system       额外用 sudo 把桌面入口与图标装到 /usr/share，使其出现在 COSMIC 应用列表"
            exit 0
            ;;
        *)
            echo "未知参数: $arg" >&2
            exit 1
            ;;
    esac
done

if [ "$build" = 1 ]; then
    cargo build --release --manifest-path "$ROOT/Cargo.toml"
fi

BIN="$ROOT/target/release/cosmic-clipboard"
if [ ! -x "$BIN" ]; then
    echo "找不到 $BIN，请先去掉 --no-build 重新运行" >&2
    exit 1
fi

install -Dm755 "$BIN" "$PREFIX/bin/cosmic-clipboard"
install -Dm755 "$ROOT/scripts/clipctl" "$PREFIX/bin/clipctl"
install -Dm644 "$ROOT/scripts/$SERVICE" "$HOME/.config/systemd/user/$SERVICE"
tmp="$(mktemp)"
sed "s|^Exec=cosmic-clipboard\$|Exec=$PREFIX/bin/cosmic-clipboard|" \
    "$ROOT/desktop/$APP_ID.desktop" > "$tmp"
install -Dm644 "$tmp" "$PREFIX/share/applications/$APP_ID.desktop"
rm -f "$tmp"
install -Dm644 "$ROOT/data/icons/$APP_ID.svg" \
    "$PREFIX/share/icons/hicolor/scalable/apps/$APP_ID.svg"

systemctl --user daemon-reload
if systemctl --user enable --now ydotool.service 2>/dev/null; then
    echo "已启用 ydotool.service"
else
    echo "未启用 ydotool.service（未安装 ydotool 时可忽略，自动粘贴会失效）"
fi
systemctl --user enable --now "$SERVICE"
echo "已启用 $SERVICE"

if [ "$shortcut" = 1 ]; then
    if [ ! -f "$SHORTCUTS" ]; then
        echo "未找到 COSMIC 自定义快捷键文件，请在系统设置里手动把 Super+V 绑定到 cosmic-clipboard"
    elif grep -q "cosmic-clipboard" "$SHORTCUTS"; then
        echo "Super+V 快捷键已存在，未改动"
    elif grep -q '(modifiers: \[Super\], key: "v")' "$SHORTCUTS"; then
        echo "Super+V 已被其他命令占用，未改动；请在系统设置里手动绑定"
    else
        tmp="$(mktemp)"
        awk -v entry="    (modifiers: [Super], key: \"v\"): Spawn(\"$PREFIX/bin/cosmic-clipboard\")," '
            /^}[[:space:]]*$/ && !done { print entry; done = 1 }
            { print }
        ' "$SHORTCUTS" > "$tmp"
        cat "$tmp" > "$SHORTCUTS"
        rm -f "$tmp"
        echo "已绑定 Super+V"
    fi
fi

if [ "$system" = 1 ]; then
    sudo install -Dm644 "$PREFIX/share/applications/$APP_ID.desktop" \
        "/usr/share/applications/$APP_ID.desktop"
    sudo install -Dm644 "$ROOT/data/icons/$APP_ID.svg" \
        "/usr/share/icons/hicolor/scalable/apps/$APP_ID.svg"
    sudo gtk-update-icon-cache -f /usr/share/icons/hicolor >/dev/null
    echo "已安装到系统目录：/usr/share/applications/$APP_ID.desktop"
fi

echo "安装完成：$PREFIX/bin/cosmic-clipboard"
