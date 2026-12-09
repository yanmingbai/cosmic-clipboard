#!/bin/sh
log="$HOME/.cache/cliphist-pick.log"
exec >>"$log" 2>&1
echo "=== $(date '+%F %T') start"

notify() {
    gdbus call --session --dest org.freedesktop.Notifications \
        --object-path /org/freedesktop/Notifications \
        --method org.freedesktop.Notifications.Notify \
        "剪切板历史" 0 "" "$1" "$2" "[]" "{}" 3000 >/dev/null 2>&1
}

CLEAR_ENTRY="—— 清理剪切板历史 ——"

chosen=$(
    { printf '%s\n' "$CLEAR_ENTRY"; cliphist list; } |
    fuzzel --dmenu --prompt "剪贴板> " --placeholder "输入关键词筛选，Esc 取消" --width 70
)
echo "fuzzel rc=$? chosen=[$chosen]"

if [ "$chosen" = "$CLEAR_ENTRY" ]; then
    choice=$(
        printf '%s\n' "全清空（删除全部历史）" "保留最近 30 天" "保留最近 7 天" |
        fuzzel --dmenu --prompt "清理历史> " --width 40
    )
    echo "manage choice=[$choice]"
    before=$(cliphist list 2>/dev/null | wc -l)
    case "$choice" in
        "全清空（删除全部历史）")
            cliphist wipe ;;
        "保留最近 30 天")
            "$HOME/.local/bin/cliphist-retain" 30 ;;
        "保留最近 7 天")
            "$HOME/.local/bin/cliphist-retain" 7 ;;
        *)
            exit 0 ;;
    esac
    echo "cleanup rc=$?"
    after=$(cliphist list 2>/dev/null | wc -l)
    notify "清理完成" "删除了 $((before - after)) 条，剩余 $after 条"
elif [ -n "$chosen" ]; then
    printf '%s' "$chosen" | cliphist decode | wl-copy
    echo "wl-copy rc=$?"
    sleep 0.4
    ydotool key -d 60 29:1 47:1 47:0 29:0
    echo "ydotool rc=$?"
fi
