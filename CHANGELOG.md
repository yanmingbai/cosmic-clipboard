# 更新日志

版本号遵循 [语义化版本](https://semver.org/lang/zh-CN/)，条目格式参考 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/)。

## [0.2.1] - 2026-12-11

### 新增

- 桌面入口新增 `Name[en]=Clipboard History`，英文系统下应用列表显示英文名
- 英文 README（`README.en.md`）
- README 增加界面截图与演示 GIF（英文界面 + 演示数据）

### 变更

- CI 增加 `cargo fmt --check` 与 `cargo clippy --all-targets -- -D warnings` 门禁
- 全仓库按 rustfmt 格式化，并消除全部 clippy 告警

## [0.2.0] - 2026-12-11

首个发布版本。

### 新增

- 自带 SQLite 存储与原生 `zwlr-data-control` 监听，不依赖 cliphist；支持从 cliphist 迁移历史
- GUI：列表、实时搜索、分类页签（文本 / 图片 / 文件 / 收藏夹）、图片缩略图、收藏
- 文件条目：记录文件名与路径，按 `text/uri-list` 重新提供，原文件缺失时标 ⚠
- 条目操作面板：编辑内容、用默认浏览器搜索、收藏、删除
- 面板多选：批量删除、合并成一条、批量收藏
- 回收站：默认开启、保留 30 天，可恢复、彻底删除或清空；设置页可关闭或调整保留天数
- 设置页：隐私模式、历史条数上限（含「永久」）、自动清理天数、回收站、界面语言（7 种）；下拉框支持键盘（回车展开、上下键选择、回车确认）
- 键盘导航：Tab 只跨层级移动，同级用方向键循环；窗口失焦自动退出；单实例
- 管理命令 `clipctl`：status / enable / disable / start / stop / restart / clear / retain / private / shortcut / uninstall
- deb 打包脚本 `scripts/build-deb.sh` 与 GitHub Actions 自动发布
- `src/db.rs` 单元测试，CI 每次推送自动构建并测试
