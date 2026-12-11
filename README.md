# cosmic-clipboard

[简体中文](README.md) | [English](README.en.md)

面向 **Pop!_OS** 系统的剪切板历史管理器，基于 Pop!_OS 官方桌面环境 **COSMIC** 的 UI 框架 [libcosmic](https://github.com/pop-os/libcosmic) 开发。自带 SQLite 存储，通过 Wayland 的 `zwlr-data-control` 协议原生监听剪切板，不依赖外部历史工具。在 Pop!_OS 的 COSMIC 桌面上绑定一个快捷键（如 `Super+V`）即可随时呼出，搜索历史、点击或回车直接粘贴。

在 Pop!_OS 26.04（COSMIC 桌面）上开发和测试。

## 截图

演示（搜索 → 切页签 → 展开操作面板）：

![演示](docs/screenshots/demo.gif)

| 列表 | 搜索 | 操作面板 |
| --- | --- | --- |
| ![列表](docs/screenshots/list.png) | ![搜索](docs/screenshots/search.png) | ![操作面板](docs/screenshots/action-panel.png) |

| 图片 | 文件 | 收藏夹 |
| --- | --- | --- |
| ![图片](docs/screenshots/images.png) | ![文件](docs/screenshots/files.png) | ![收藏夹](docs/screenshots/favorites.png) |

| 多选 | 设置 | 清理历史 | 回收站 |
| --- | --- | --- | --- |
| ![多选](docs/screenshots/multi-select.png) | ![设置](docs/screenshots/settings.png) | ![清理历史](docs/screenshots/clear-history.png) | ![回收站](docs/screenshots/recycle-bin.png) |

截图用的是英文界面和演示数据，不含真实历史内容。

## 功能

- 列表 + 实时搜索过滤（最多显示 400 条）
- 分类页签：文本 / 图片 / 文件 / 收藏夹（默认文本），搜索栏下方切换；搜索关键词同时在当前页签内过滤；`Ctrl+1` ~ `Ctrl+4` 直接切页签并把焦点交还搜索框
- 长文本自动截断并显示省略号，不会盖住右侧的下拉按钮和滚动条；滚动条固定占位，不浮在内容上面
- 图片条目在列表左侧显示缩略图
- 文件条目：复制文件时同时记录文件名和路径，列表显示文件名，鼠标悬停显示完整路径；点击后把文件按 `text/uri-list` 重新放进剪切板，在文件管理器里粘贴即可把文件复制到当前目录；原文件已被删除或移动的条目会标上 ⚠
- 收藏：展开条目的操作面板，点「收藏」按钮即可收藏或取消；已收藏的条目在列表里带星标图标，置顶条目带图钉图标；收藏夹页签只显示已收藏条目
- 条目操作面板：展开条目后有六个按钮——搜索（用默认浏览器搜该条目内容）、收藏、编辑（保存后改写原条目）、置顶（只影响排序，置顶条目仍会被清理）、删除、多选
- 面板多选：勾选多条后批量删除、合并成一条、批量收藏
- 清理历史：全清空 / 保留最近 30 天 / 保留最近 7 天，收藏夹条目与文件条目不会被清理
- 回收站：默认开启，删除的条目先进回收站（默认保留 30 天），可恢复、彻底删除或清空；设置页可关闭回收站（关闭后删除即物理删除）或调整保留天数（7 / 30 / 90 天）
- 设置页：窗口左上角（与最小化 / 最大化按钮同一行）的齿轮图标进入，可调隐私模式、历史条数上限（永久 / 100 / 200 / 500 / 1000）、自动清理天数（从不 / 7 / 30 / 90 天）、回收站开关与保留天数；数字选项都是下拉框，聚焦后回车展开、上下键选择、回车确认，`Esc` / `Tab` 收起；改动立即生效并写入 `~/.config/cosmic-clipboard/settings.conf`；「返回列表」按钮在页面右下角
- 界面语言：设置页「界面 → 语言」用下拉框切换（与系统设置的语言选项同样的下拉样式），预置简体中文 / English / 日本語 / 한국어 / Deutsch / Français / Español，切换后立即生效并写入配置（`lang = zh-CN` 等）
- 键盘导航：`↑` / `↓` 在条目间移动（超出可视区自动滚动），回车粘贴选中项，点击也可粘贴；`Tab` / `Shift+Tab` 只在不同层级之间移动（标题栏按钮 → 搜索框 → 条目 → 下拉按钮 → 操作面板 → 清理历史），同一层级内用 `←` / `→` 切换（条目层级用左右键换页签，操作面板内切换六个按钮）；多选模式下空格勾选当前条目
- 回车 / 点击粘贴：文本与图片用 `wl-copy` 写入剪切板；文件条目改用自带的 `--serve` 以 data-control 协议同时提供全部 MIME 类型（`text/uri-list`、`x-special/gnome-copied-files` 等），再经 ydotool 自动注入 `Ctrl+V`；原先是「剪切」的条目重新提供时一律按「复制」处理
- 原生监听：完整枚举 MIME 类型，图片等二进制内容按原始格式保存；带密码提示标记的剪切板内容不入库
- 隐私模式：设置页或 `clipctl private on` 开启后暂停记录新内容
- 单实例窗口：再次呼出时聚焦已有窗口（DBus 激活）
- `Esc` 关闭窗口，窗口失去焦点时自动退出
- 可从 cliphist 一键迁移历史（`--import-cliphist`）

## 工作原理

```
cosmic-clipboard --daemon（systemd 用户服务，常驻）
        │  zwlr_data_control 协议监听剪切板（完整 MIME 列表）
        ▼
SQLite 数据库 ~/.local/share/cosmic-clipboard/history.db
        │
        ▼
cosmic-clipboard 窗口（Super+V）读取展示
        │ 回车/点击
        ▼
从数据库取内容 → wl-copy 或 --serve（多 MIME）→ ydotool 注入 Ctrl+V
```

同一个可执行文件既是 GUI 也是守护进程，通过子命令区分：

| 子命令 | 作用 |
| --- | --- |
| （无参数） | 打开 GUI 窗口 |
| `--daemon` | 常驻监听剪切板并入库（systemd 服务运行） |
| `--count` | 打印历史条目数 |
| `--clear` | 清空历史（保留收藏夹与文件条目） |
| `--retain DAYS` | 只保留最近 N 天（保留收藏夹与文件条目） |
| `--serve ID` | 把指定条目的全部 MIME 类型重新提供到剪切板（60 秒后自动退出），供 GUI 粘贴文件条目时调用 |
| `--import-cliphist [ID...]` | 从 cliphist 导入历史（迁移用，之后可卸载 cliphist）；可列出要跳过的条目 ID |

## 组成

| 路径 | 说明 |
| --- | --- |
| `src/app.rs` | GUI（libcosmic / iced）：搜索、页签、列表、缩略图、收藏、文件路径提示、缺失文件标记、粘贴、清理与设置界面 |
| `src/config.rs` | 设置项读写（`~/.config/cosmic-clipboard/settings.conf`，含界面语言）与隐私模式标记 |
| `src/i18n.rs` | 界面文案表：7 种预置语言（简体中文 / English / 日本語 / 한국어 / Deutsch / Français / Español） |
| `src/db.rs` | SQLite 存储层：入库去重、列表、收藏标记、文件条目识别与路径解析、取内容、清空、保留策略、条数上限、cliphist 导入 |
| `src/watcher.rs` | data-control 协议守护进程：监听、MIME 归一化、敏感内容过滤、入库与按设置自动清理 |
| `src/serve.rs` | data-control 协议数据源：把一条记录的多种 MIME 同时提供给剪切板 |
| `src/main.rs` | 入口与子命令分发 |
| `scripts/cosmic-clipboard-watch.service` | systemd 用户服务，运行 `--daemon` 监听 |
| `scripts/clipctl` | 管理命令：`status / enable / disable / start / stop / restart / clear / retain DAYS / private on/off / shortcut / uninstall` |
| `scripts/install.sh` | 一键安装脚本：构建、安装、启用服务、绑定 `Super+V` |
| `desktop/` | 桌面入口（显示在应用列表与 Dock，可固定到 Dock） |
| `data/icons/` | 自带应用图标（SVG）；源码安装装到 `~/.local/share/icons/hicolor/scalable/apps/`，deb 装到 `/usr/share/icons/hicolor/scalable/apps/` |
| `.github/workflows/ci.yml` | GitHub Actions：推送 / PR 时自动构建并跑单元测试 |
| `scripts/build-deb.sh` | 打包脚本：生成 `dist/cosmic-clipboard_<版本>_<架构>.deb` |
| `packaging/debian/` | deb 元数据：`control`、`postinst`、`prerm`、`copyright` |
| `LICENSE` / `CHANGELOG.md` | MIT 许可证与更新日志 |
| `.github/workflows/release.yml` | GitHub Actions：推送 `v*` 标签时构建 deb 并发布到 Releases |
| `docs/screenshots/` | 界面截图与演示 GIF（英文界面 + 演示数据） |

## 依赖

- 运行时：`wl-clipboard`（写入剪切板）、`ydotool`（自动粘贴按键注入，需要 uinput 权限，通常由 `ydotool.service` 提供）
- 迁移：可选安装 `cliphist`，仅在执行 `--import-cliphist` 时需要
- 构建：Rust 工具链（edition 2024）；在 COSMIC 桌面上构建可自动满足 libcosmic 的系统库
- 打包：`dpkg-deb`（`dpkg` 自带），不需要 fakeroot 或 cargo-deb

## 构建

```sh
cargo build --release
```

产物：`target/release/cosmic-clipboard`

## 测试

```sh
cargo test
```

`src/db.rs` 内置单元测试，用临时数据库覆盖入库去重、空内容忽略、清空 / 保留策略 / 条数上限对收藏夹与文件条目的豁免、条数上限为「永久」时不裁剪、列表分类、MIME 取用、收藏切换、预览截断与文件 URI 解析，不触碰真实历史数据。

## 打包

```sh
sh scripts/build-deb.sh             # 先 cargo build --release，再打包
sh scripts/build-deb.sh --no-build  # 复用已有产物
```

产物：`dist/cosmic-clipboard_<版本>_<架构>.deb`。版本号取自 `Cargo.toml`，架构取自 `dpkg --print-architecture`，包内文件属主统一为 root（`dpkg-deb --root-owner-group`）。自检用 `dpkg-deb -I` 与 `dpkg-deb -c`。

## 安装

### deb 包（推荐）

从 [Releases](https://github.com/yanmingbai/cosmic-clipboard/releases) 下载 `.deb` 后：

```sh
sudo apt install ./cosmic-clipboard_0.2.0_amd64.deb
```

也可以双击下载的 `.deb`，让 COSMIC Store 打开并安装。

装完即可使用：

- 可执行文件在 `/usr/bin/cosmic-clipboard`，管理命令在 `/usr/bin/clipctl`
- 桌面入口与图标装到 `/usr/share`，应用列表里能直接搜到「剪切板历史」
- 监听服务装到 `/usr/lib/systemd/user` 并带 `default.target.wants` 链接，下次登录自动启动；想立刻启动用 `clipctl enable`
- `wl-clipboard` 与 `ydotool` 作为 Recommends 会被 apt 一并安装
- 可选：`clipctl shortcut` 绑定 `Super+V`（会修改 COSMIC 自定义快捷键）

不要和源码安装并存：`~/.local/bin` 里的同名文件会遮住 `/usr/bin`，`~/.config/systemd/user` 里的同名单元会遮住 deb 的单元。先执行 `clipctl uninstall` 清掉源码安装（它会删除历史数据，需要保留就先备份 `~/.local/share/cosmic-clipboard`）。

### 源码安装

```sh
sh scripts/install.sh
```

脚本会依次：构建 release 版本 → 安装可执行文件、`clipctl`、systemd 服务、桌面入口和应用图标到 `~/.local/` → 启用 `ydotool.service` 与 `cosmic-clipboard-watch.service` → 在 COSMIC 自定义快捷键里写入 `Super+V`（已绑定或已存在同名项时跳过，不改动原文件）。

可选参数：

| 参数 | 作用 |
| --- | --- |
| `--no-build` | 跳过构建，直接安装已有的 `target/release/cosmic-clipboard` |
| `--no-shortcut` | 不修改快捷键配置 |
| `--system` | 额外用 `sudo` 把桌面入口与图标装到 `/usr/share`，让应用出现在 COSMIC 应用列表的「工具」页签（主页只显示不属于任何分类的应用） |
| `-h` / `--help` | 显示帮助 |

安装前缀可用环境变量覆盖：`PREFIX=/usr/local sh scripts/install.sh`。

从 cliphist 迁移旧历史：

```sh
cosmic-clipboard --import-cliphist
```

## 使用

- `Super+V` 呼出窗口，输入关键词筛选，`↑` / `↓` 选择，回车或点击粘贴，`Esc` 关闭；点其他窗口会自动退出
- 搜索栏下方用「文本 / 图片 / 文件 / 收藏夹」页签切换分类（默认文本），也可以用 `Ctrl+1` ~ `Ctrl+4` 直接切换；选中条目后点右侧的下拉按钮展开操作面板，在里面收藏、置顶、编辑、搜索、删除或进入多选
- 「文件」页签里的条目显示文件名，悬停看完整路径；点击后切到文件管理器窗口按 `Ctrl+V`，文件或文件夹会被复制到当前目录（焦点在文本编辑器时粘贴出来的是路径文本）；带 ⚠ 的条目表示原文件已不存在
- 点窗口左上角的齿轮图标进入设置页，可切换隐私模式、调整历史条数上限和自动清理天数、开关回收站并调整保留天数、在「界面 → 语言」下拉框里切换界面语言；设置页里按 `Esc` 或点右下角的「返回列表」回到列表
- 命令行管理：`clipctl status`、`clipctl clear`、`clipctl retain 7`、`clipctl private on` 等

## 常见问题

- **粘贴后没有自动出现 Ctrl+V 的效果**：检查 `ydotool.service` 是否在运行、当前用户是否有 uinput 权限；不影响“内容已复制到剪切板”，仍可手动 Ctrl+V。
- **服务启动失败，提示不支持 zwlr_data_control_manager_v1**：需要 COSMIC / wlroots 系合成器，原版 GNOME Mutter 不支持该协议。
- **窗口启动慢或无图标**：确认桌面入口已安装且 `StartupWMClass=io.github.bym.CosmicClipboard` 未被修改。
- **Dock 里仍显示旧的通用剪切板图标**：COSMIC 面板会缓存桌面入口，重新登录（或重启面板）后才会换成 `data/icons/` 里的自带图标。

## 卸载

deb 安装：

```sh
clipctl disable              # 停用监听服务（可选）
sudo apt remove cosmic-clipboard
```

历史数据 `~/.local/share/cosmic-clipboard` 与配置 `~/.config/cosmic-clipboard` 不由 apt 管理，卸载后需要手动清理。

源码安装：

```sh
clipctl uninstall
```

会停止并删除服务、可执行文件、桌面入口、应用图标、数据库目录和 `Super+V` 快捷键；用 `--system` 装到 `/usr/share` 的桌面入口与图标也会一并删除（需要 `sudo`）；根据提示可用 `apt remove` 移除依赖包。

## 发布

1. 修改 `Cargo.toml` 的 `version`，并在 `CHANGELOG.md` 写好该版本条目
2. 提交并推送后打标签推送：`git tag v0.2.0 && git push origin v0.2.0`
3. `.github/workflows/release.yml` 自动跑测试、构建 deb、生成 `SHA256SUMS`，并创建 GitHub Release（标题为标签名，说明由 `gh release create --generate-notes` 生成）

标签必须与 `Cargo.toml` 的版本一致（`v` + 版本号），不一致时工作流直接失败。
