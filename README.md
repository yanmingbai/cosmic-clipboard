# cosmic-clipboard

面向 **Pop!_OS** 系统的剪切板历史管理器，基于 Pop!_OS 官方桌面环境 **COSMIC** 的 UI 框架 [libcosmic](https://github.com/pop-os/libcosmic) 开发，是 [cliphist](https://github.com/sentriz/cliphist) 的图形前端。在 Pop!_OS 的 COSMIC 桌面上绑定一个快捷键（如 `Super+V`）即可随时呼出，搜索历史、点击或回车直接粘贴。

在 Pop!_OS 26.04（COSMIC 桌面）上开发和测试。

## 功能

- 列表 + 实时搜索过滤（最多显示 400 条）
- 回车 / 点击粘贴：`cliphist decode | wl-copy` 写入剪切板，并经 ydotool 自动注入 `Ctrl+V`
- 清理历史：全清空 / 保留最近 30 天 / 保留最近 7 天
- 单实例窗口：再次呼出时聚焦已有窗口（DBus 激活）
- `Esc` 关闭窗口

## 工作原理

```
wl-paste --watch（cliphist-daemon.sh）
        │  监听文本/图片复制
        ▼
cliphist-store（入库 + 记录时间戳 ~/.cache/cliphist-idtimes）
        ▼
cliphist list ◄── cosmic-clipboard 窗口读取并展示
                          │ 回车/点击
                          ▼
              cliphist decode | wl-copy → ydotool 注入 Ctrl+V
```

## 组成

| 路径 | 说明 |
| --- | --- |
| `src/` | GUI 程序源码（libcosmic / iced） |
| `scripts/cliphist-store` | cliphist store 包装，另记录条目时间戳到 `~/.cache/cliphist-idtimes` |
| `scripts/cliphist-daemon.sh` | 用 `wl-paste --watch` 监听文本/图片并入库 |
| `scripts/cliphist-retain` | 按天数保留历史（依赖时间戳记录） |
| `scripts/cliphist-pick.sh` | fuzzel 版选择器（无 GUI 时的替代方案） |
| `scripts/cliphist-watch.service` | systemd 用户服务，运行入库守护 |
| `scripts/clipctl` | 管理命令：`status / start / stop / restart / clear / retain DAYS / uninstall` |
| `desktop/` | 桌面入口（NoDisplay，仅作 Super+V 快捷键的启动目标） |

## 依赖

- `cliphist`、`wl-clipboard`（Wayland 剪切板历史）
- `ydotool`（自动粘贴按键注入，需要 uinput 权限，通常由 `ydotool.service` 提供）
- 构建：Rust 工具链（edition 2024）；在 COSMIC 桌面上构建可自动满足 libcosmic 的系统库

## 构建

```sh
cargo build --release
```

产物：`target/release/cosmic-clipboard`

## 安装

```sh
install -Dm755 target/release/cosmic-clipboard ~/.local/bin/cosmic-clipboard
install -Dm755 scripts/clipctl scripts/cliphist-* ~/.local/bin/
install -Dm644 scripts/cliphist-watch.service ~/.config/systemd/user/cliphist-watch.service
install -Dm644 desktop/io.github.bym.CosmicClipboard.desktop ~/.local/share/applications/
systemctl --user enable --now cliphist-watch.service
```

然后在 Pop!_OS 系统设置的快捷键中把 `Super+V` 绑定到 `cosmic-clipboard`。

## 使用

- `Super+V` 呼出窗口，输入关键词筛选，回车或点击粘贴，`Esc` 关闭
- 命令行管理：`clipctl status`、`clipctl clear`、`clipctl retain 7` 等

## 常见问题

- **粘贴后没有自动出现 Ctrl+V 的效果**：检查 `ydotool.service` 是否在运行、当前用户是否有 uinput 权限；不影响“内容已复制到剪切板”，仍可手动 Ctrl+V。
- **「保留最近 N 天」提示时间日志不存在**：时间戳由 `cliphist-store` 在每次复制时写入，启用 `cliphist-watch.service` 后复制几次即可生成。
- **窗口启动慢或无图标**：确认桌面入口已安装且 `StartupWMClass=io.github.bym.CosmicClipboard` 未被修改。

## 卸载

```sh
clipctl uninstall
```

会停止并删除服务与脚本、桌面入口，清空历史；根据提示可用 `apt remove` 移除软件包。
