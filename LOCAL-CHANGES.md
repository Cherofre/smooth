# Smooth 0.6.0 本地测试版

本地改编日期为 2026-12-29。基于 https://github.com/fursonek/smooth/tree/v0.6.0，按原项目的 GPL-3.0-only 许可证提供，许可证全文见 LICENSE。非官方构建，未签名。

## 音量浮条

| 深色主题 | 浅色主题 |
| --- | --- |
| ![深色主题的音量浮条](docs/wheel-dark.png) | ![浅色主题的音量浮条](docs/wheel-light.png) |

## 运行和切回

本版沿用原版的单实例机制和 %LOCALAPPDATA%\Smooth 数据目录。请先从 Smooth 菜单正常退出原版，再启动自己编译的程序（可重命名为 Smooth-0.6.0-custom.exe）。如果原版仍在运行，双击测试版只会打开当前实例的设置。需要切回时，正常退出测试版后打开原来的 smooth.exe。请保留原版，安装官方更新可能覆盖定制功能。

## 本地改动

- 保留状态区域和胶囊区域的滚轮调音量操作。小喇叭、52 个逻辑像素的短音量条及百分比在鼠标上方独立显示，浮条宽度固定，最后一次滚动 800 毫秒后收起，任务栏隐藏时取消。键盘音量键继续使用原先的音量条。
- 任务栏只显示剩余空间时，磁盘容量查询间隔约为 30 秒。展开磁盘详情和显示磁盘活动时按原有频率采样。数值可能有几十秒延迟。
- 每块屏幕的任务栏完全隐藏后，合并不涉及可见面板的普通数据重绘。重新显示时使用最新状态。保留通知、快捷键和计时器，不额外轮询。
- 开启主页音乐且没有可用的系统媒体会话时，借助原有任务栏窗口列表匹配 cloudmusic.exe 的“歌名 - 歌手”标题。此模式仅显示文字和应用图标，点击主页内的歌名可切回应用。不会推测播放状态或进度。暂停时标题可能保留，完全收进系统托盘后如果没有任务栏窗口，可能无法显示。带分隔符的歌名或歌手名可能拆分不准。系统媒体会话优先。
- 其他功能和配置格式沿用原版。

## 本地复现

Windows x64、Rust 1.93.0 MSVC、Visual Studio C++ 工具及 Windows SDK。进入源码根目录后运行以下命令。

```powershell
cargo build --locked --release -p smooth-shell
cargo test --locked --release -p smooth-shell
```

生成的程序在 target\release\smooth.exe。附带的网易云现场测试需要先打开显示“歌名 - 歌手”标题的网易云音乐窗口，再运行以下命令。

```powershell
cargo test --locked --release -p smooth-shell live_cloud_title -- --ignored
```
