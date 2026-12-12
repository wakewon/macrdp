# 按连接创建虚拟屏与移动端图形压缩

本预览版来自 `wakewon/macrdp` 的 `codex/session-display-mobile` 分支。仓库首页的发行版徽章指向上游，分支的安装包请从 [GitHub Actions](https://github.com/wakewon/macrdp/actions/workflows/session-mobile.yml) 下载。

## 切换版本

- 请在本机旁边或有备用访问方式时切换。控制器的 Apply 会重启运行中的服务，当前 RDP 会话会断开。先保留原来的两个应用和设置，方便回退。
- 下载成功构建的 `macrdp-arm64-adhoc-…` 压缩包。解压后在包含 DMG 的目录运行 `shasum -a 256 -c macrdp-arm64-adhoc-*.dmg.sha256`。确认校验通过后再使用。
- 此构建仅适用于 Apple Silicon，使用临时签名，未经 Apple 公证，不包含 USB 和相机的开发者授权。更换签名后，macOS 可能要求重新授予屏幕录制和辅助功能权限。
- 在本机停止旧版服务后再替换 macrdp.app 和 macrdpController.app。不要同时启动两个版本。需要回退时，同样先停服务，再换回原先的两个应用。新版不会恢复旧版的尺寸缓存。

## 保留主控端分辨率

开启控制器 Display 中的 **Headless virtual display**。默认情况下，客户端协商的尺寸优先。连接期间收到显示布局请求时，服务会在当前虚拟屏上调整模式。客户端没有提供有效尺寸时，才使用 `VD_WIDTH` 和 `VD_HEIGHT` 作为后备值。保留 `MAX_CLIENT_SIZE` 会限制最大尺寸。要允许跟随，请确保 Extra flags 中没有 `--no-client-resolution`。部分客户端只在重新连接时发送新尺寸。

虚拟屏在已接受的会话开始采集时创建。断开后会先恢复物理屏幕，再释放虚拟屏。刚刚切换物理屏状态时，可能需要等待系统完成这个切换，快速重连也会等待上一次清理结束。屏幕排列只在内存中保存，显示器或模式改变时会跳过过期的恢复操作。

- 要尽量保留本地布局，使用 `PRIMARY_MODE=none`，关掉窗口跟随和远程主屏选项。本地屏幕仍可见，远程桌面开始时可能没有窗口。
- `PRIMARY_MODE=detach` 会暂时停用本地屏幕，macOS 会重新安排窗口。原有模式不会被预览版擅自修改。窗口、桌面图标、空间的位置都无法保证逐一复原。

旧的 `~/Library/Application Support/macrdp/last-session-size` 和对应的 `.tmp` 只在启用虚拟屏启动时清理，仅处理内容符合旧版格式的常规文件。每个用户的同一虚拟显示器复用固定标识，遇到冲突只重试原标识。不同的 HiDPI 模式或额外屏幕可能有各自的系统记录。macOS 管理 ColorSync 和 WindowServer 的记录，预览版不会批量删除 ICC、修改系统偏好文件，或清除旧版曾创建的系统配置。

## 验证移动端

在 Media 中保持 H.264 和 RemoteFX Progressive 开启。单屏、BGRA 采集、EGFX 走 TCP 时，新路径默认可用。对应的配置如下，已有设置符合条件时不用修改。

```ini
ENABLE_H264=1
MULTI_MONITOR=0
CAPTURE_NV12=0
UDP_MIGRATE_EGFX=0
DISABLE_PROGRESSIVE=0
```

1. 从 Windows App 连接。检查服务日志中的 `RemoteFX Progressive active`、`H.264 active` 或 `serving legacy BitmapUpdate`，以后续成功协商为准。客户端在 [EGFX 10.4 能力集](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-rdpegfx/be5ea8da-44db-478d-b55c-d42d82f11d26) 中声明 `AVC_DISABLED` 时不能强制发送 H.264。兼容的 10.4 至 10.7 客户端会优先使用 Progressive。
2. 输入一段文字、快速滚动后立刻停下、切到后台再回来、横竖屏切换。确认静止后的内容完整、触控位置正确。断开后检查物理屏排列、虚拟屏是否消失，再立即重连。
3. 需要对比时，在同一分辨率、相同网络和相同操作时长下，分别记录两次会话的发送字节。关闭控制器的 **RemoteFX Progressive** 或设置 `DISABLE_PROGRESSIVE=1` 即可对比兼容位图路径，桌面端仍可用 H.264。不要在仅有的远程连接中点击 Apply。
4. Progressive 使用 `BITRATE` 控制发帧间隔，单次额外等待最多 200 毫秒，确认等待另计。全屏持续运动时可能明显超过目标带宽。CI 检测的是合成画面的压缩数据、解码结果及刷新区域，实际流量包含传输开销。

## 跟进上游

在分支工作树中确认没有未提交改动后执行以下命令。先检查合并结果并解决冲突，再推送到自己的 fork。推送这个分支会自动执行 macOS 构建与测试、Linux 测试及 FreeRDP 解码检查。

```sh
git fetch upstream main
git merge upstream/main
git push origin HEAD
```
