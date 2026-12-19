# macrdp 上游审阅跟进与云端验证

基线为 [clintcan/macrdp v0.19.3 主线 6f036b2](https://github.com/clintcan/macrdp/commit/6f036b2ec9ffb160a19b24734c963d805d7e68a8)。本轮只更新了 fork 中的独立副本和日用分支。上游三个待审 PR 的源提交分别保留在 #391 `fae0bbe`、#379 `a58a453`、#378 `b6196ac`。

**仍有待验证项。** #391 的 FreeRDP 虚拟屏测试通过，主屏偶尔未及时显示最后一次局部修改，iOS Windows App 也还缺真机验证。建议保留这两项待办。#379 与 #378 的代码调整及拆分均已在 fork 中完成。

## 建议审阅顺序

| 上游反馈 | 本轮独立分支 | 云端记录 |
|---|---|---|
| [#391 位图更新](https://github.com/clintcan/macrdp/pull/391#issuecomment-7806254268) | [9f1f1eb](https://github.com/wakewon/macrdp/tree/codex/review-391) | [Rust、格式、Clippy](https://github.com/wakewon/macrdp/actions/runs/50504451072) |
| [#379 Progressive](https://github.com/clintcan/macrdp/pull/379#pullrequestreview-6351905635) | [c5f9c68](https://github.com/wakewon/macrdp/tree/codex/review-379) | [独立配置与解码](https://github.com/wakewon/macrdp/actions/runs/50505108350) |
| 先 #391 再 #379 | [17e96fa](https://github.com/wakewon/macrdp/tree/codex/review-379-after-391) | [按顺序重放](https://github.com/wakewon/macrdp/actions/runs/50506394064) · [合并验证](https://github.com/wakewon/macrdp/actions/runs/50505122030) |
| [#378 暂缓的虚拟屏改动](https://github.com/clintcan/macrdp/pull/378#pullrequestreview-6337101285) | [3d0fbb1](https://github.com/wakewon/macrdp/tree/codex/review-378) | [完整分支与 WindowServer](https://github.com/wakewon/macrdp/actions/runs/50506151683) |

[#391 的补充提交](https://github.com/wakewon/macrdp/commit/9f1f1eb45e971cfc9c69974739f9b97d6bea5c54)保留小型原生脏矩形边界，新增原生模式下超过 4096 像素的矩形仅局部变化的回归用例，恢复协商和缩放的提示日志，更新 UDP 文档。

[#379 的协商修复](https://github.com/wakewon/macrdp/commit/1dfef97)让关闭或不满足启用条件时的 AVC 判断与主线保持一致，提交和激活路径都检查 Progressive 开关。独立审阅版默认关闭 Progressive。码率标签恢复为“上限”，[已知问题](https://github.com/wakewon/macrdp/blob/codex/review-379/docs/known-quirks.md#L28)明确没有合适编码时须拒绝 EGFX，避免已经确认 EGFX 后改发旧位图。

两份独立副本都以同一主线为起点。若 #391 先落地，请使用 [review-379-after-391 的后九个提交](https://github.com/wakewon/macrdp/compare/9f1f1eb45e971cfc9c69974739f9b97d6bea5c54...17e96fa90511950c02d2517ad51affc5d35943ab)，其中已处理暂存帧调用签名变化。两条独立分支直接自动合并会漏掉这个参数变化。顺序重放版与组合验证版的 Git 文件树相同。

独立检查由 [fork 专用工作流](../.github/workflows/review-420.yml)触发。运行标题中的完整提交号是工作流检出的待测版本，GitHub 页面显示的触发提交则属于验证分支。日用分支另有自己的构建工作流。两种工作流都在 GitHub 托管环境中运行。

## #378 拆分

四个基础修复均能从主线单独取用，见[逐项测试](https://github.com/wakewon/macrdp/actions/runs/50505500789)。

- [显示器身份](https://github.com/wakewon/macrdp/tree/codex/review-378-identity)复用同一用户的标识，并核对系统实际恢复的模式。
- [CoreGraphics 句柄](https://github.com/wakewon/macrdp/tree/codex/review-378-owner)由独立进程持有，父进程关闭通道时退出。
- [重连](https://github.com/wakewon/macrdp/tree/codex/review-378-reconnect)在采集初始化失败时显式返回错误，打断循环。
- [音频](https://github.com/wakewon/macrdp/tree/codex/review-378-audio)等待 ScreenCaptureKit 枚举目标显示器。权限错误不触发重复请求。

[独立菜单](https://github.com/wakewon/macrdp/tree/codex/review-378-menu)是控制器侧的兼容性方案。只有配套服务端提供空闲虚拟屏接口时才可用。完整分支包含服务端和菜单，可直接配套使用。独立菜单额外核对套接字提供方进程，并[测试探测、拒绝、确认、断连和超时](https://github.com/wakewon/macrdp/actions/runs/50506624314)。

完整审阅版的[生命周期改动](https://github.com/wakewon/macrdp/commit/2603130)继续默认保留虚拟主屏，额外显示器随连接结束移除。在支持断开锁定的隐藏模式下，只有启用断开锁定及 `RELEASE_DISPLAY_AFTER_LOCK=1`，且连续两次确认已锁定，才自动释放主屏。锁定关闭时，普通连接失败不会锁屏。遮挡丢失会尝试紧急锁定。恢复阶段超时记录日志并继续等待持有遮挡的任务，避免原先 20 秒超时强退后窗口落回本地。

原生系统调用卡死仍会延迟恢复。若未能确认锁定，服务会保留虚拟屏，并恢复本地输入和面板。[单屏 Mac 恢复镜像是预期行为](https://github.com/clintcan/macrdp/pull/378#issuecomment-7709736240)，此时仍可能看到远程窗口。建议将锁屏的密码要求设为“立即”。

## 实际客户端验证

[云端测试程序](live)在临时 macOS 虚拟机上使用 AppKit 绘制合成画面，运行 `--no-h264` 的 macrdp 并用真实 FreeRDP 3 客户端通过回环接口连接。首帧检查 160 个格点。快速滚动时暂停客户端读取 1.2 秒，停止后只更新一小块白色笔画。要求最终全部格点和白色笔画同时正确，且静止两秒不再变化。测试不保存桌面截图，也不修改系统授权。

### 画面完整性和到达时间

检查[独立 #391 候选](https://github.com/wakewon/macrdp/actions/runs/50506854172)和[日用分支](https://github.com/wakewon/macrdp/actions/runs/50506870413)时，均未修改待测服务端代码。下表从测试窗口提交末笔开始计时，到 FreeRDP 的 GDI 像素首次符合所有预期为止，按各次 GitHub 日志时间戳取近似值。每格对应一次运行，不能当作平均值或性能承诺。

| 场景 | #391 | 日用分支 |
|---|---|---|
| 主屏缩放 1200×590 | 28.67 秒 | 1.34 秒 |
| 主屏原生 1024×768 | 1.32 秒 | 15.40 秒 |
| 虚拟屏 1920×1080 | 0.53 秒 | 0.77 秒 |
| 虚拟屏 1200×590，1× | 0.55 秒 | 0.55 秒 |
| 主屏缩放 1600×1200 | 37.15 秒 | 35.26 秒 |

**主屏仍有偶发延迟。** 最初 25 秒的[候选版检查](https://github.com/wakewon/macrdp/actions/runs/50506288823)和[日用版检查](https://github.com/wakewon/macrdp/actions/runs/50506296451)出现超时。为区分永久丢失与迟到，后续观察窗口改为 75 秒，保持相同的像素断言和 2 秒稳定期。绿色结果只表明最终画面通过检查。

- [4 Mbit/s 限速](https://github.com/wakewon/macrdp/actions/runs/50507303363)只限制首帧之后的下行流量。虚拟屏 1200×590 通过，缩放主屏 1200×590 有一次在 75 秒观察窗口内仍没收到最后一笔。
- [未修改的上游主线](https://github.com/wakewon/macrdp/actions/runs/50507316583)也有两次缩放刷新等到下一整分钟，均比提交笔画晚 30 秒以上。这次工作流还因旧版的缩放日志文案不同而失败。[兼容两版日志后重测](https://github.com/wakewon/macrdp/actions/runs/50507562036)三组均在一秒内收到末笔。表现并不稳定。
- [诊断版的采集日志](https://github.com/wakewon/macrdp/actions/runs/50506878402)显示，部分慢样本直到整分钟才在服务端的位图比较前看到白色笔画。[窗口位置对照](https://github.com/wakewon/macrdp/actions/runs/50506394064)中，两种窗口的坐标相同。[60 fps](https://github.com/wakewon/macrdp/actions/runs/50507323554)和[重新应用采集配置](https://github.com/wakewon/macrdp/actions/runs/50507478030)都曾复现延迟。[重设采集过滤器](https://github.com/wakewon/macrdp/actions/runs/50507869751)也未消除延迟。这些实验代码只运行在验证工作流的临时目录中。

[独立的 Swift 观察程序](https://github.com/wakewon/macrdp/actions/runs/50507547294)直接使用 ScreenCaptureKit 采样同一主屏，记录中心点是否变白。在这次复现中，测试窗口的视图缓存已经包含白色笔画，独立观察程序在客户端等候期间也未及时读到对应的白色像素。这说明并非所有延迟都可以归因于 RDP 传输。仅凭这次测试，无法区分 AppKit、WindowServer 和系统录屏之间的具体责任。

### 5 秒限时复核

以下各次检查都要求在测试窗口提交末笔后约 5 秒内看到正确像素，继续观察两秒。5 秒是这次复核选定的上限。表中“超时”只代表没有在时限内看到正确画面。“—”表示本次没有测试该场景。

| 测试方式 | 主屏 1200×590 | 原生主屏 | 主屏 1600×1200 | 虚拟屏 1920×1080 | 虚拟屏 1200×590 |
|---|---|---|---|---|---|
| [#391 单独小窗口绘制末笔](https://github.com/wakewon/macrdp/actions/runs/50508333116) | 超时 | 通过 | 通过 | 通过 | 通过 |
| [日用版单独小窗口](https://github.com/wakewon/macrdp/actions/runs/50508341422) | 超时 | 通过 | 超时 | 通过 | 通过 |
| [#391 限速 4 Mbit/s](https://github.com/wakewon/macrdp/actions/runs/50508349403) | 超时 | — | — | — | 通过 |
| [#391 原视图局部重绘](https://github.com/wakewon/macrdp/actions/runs/50508357916) | 超时 | 通过 | 超时 | 通过 | 通过 |
| [#391 同时运行独立观察程序](https://github.com/wakewon/macrdp/actions/runs/50508366562) | 超时 | 超时 | 超时 | — | — |
| [上游原版，默认电源设置](https://github.com/wakewon/macrdp/actions/runs/50508971803) | 超时 | 通过 | 通过 | — | — |
| [#391，默认电源设置](https://github.com/wakewon/macrdp/actions/runs/50508954935) | 超时 | 通过 | 超时 | 通过 | 通过 |
| [日用版，默认电源设置](https://github.com/wakewon/macrdp/actions/runs/50508963914) | 超时 | 通过 | 超时 | 通过 | 通过 |

前五组使用 `--allow-sleep`。最后三组改用默认电源设置，仍由单独小窗口绘制末笔。三版在 1200×590 的缩放主屏上均有超时，因此允许休眠并非复现的必要条件。上游这次在 1600×1200 通过，两份候选未通过，现有数据无法排除候选版也会影响延迟。没有把额外采集、强制刷新或延长等待的实验改动带入产品分支。

### iOS 真机待办

iOS Windows App 仍需真机复核。可在受限带宽下连接 1200×590 的 1× 桌面，滚动含文字的页面，立即输入最后一个字符，保持屏幕静止。检查前后位置有无旧图块，以及最终字符是否无需额外操作即可显示。云端 FreeRDP 覆盖同尺寸与相同交互节奏，无法验证 Windows App 自身的绘制逻辑。

## 日用分支

[765f5dd 的 GitHub Actions](https://github.com/wakewon/macrdp/actions/runs/50506070054)通过了 739 项 macOS Rust 测试、486 项 Linux Rust 测试、57 项 Swift 测试及三项单独启用的 WindowServer 测试。另有 12 个标为忽略的 macOS 用例没有运行。FreeRDP 解码、Clippy、格式、四语言文本、被动权限探测和应用签名验证通过。安装包为 Apple Silicon 临时签名预览版，未公证。

[DMG 和 SHA-256 校验文件](https://github.com/wakewon/macrdp/actions/runs/50506070054/artifacts/17317531181) · [设置界面截图](https://github.com/wakewon/macrdp/actions/runs/50506070054/artifacts/17317022247)。GitHub 保留构建产物 30 天。

[使用说明](https://github.com/wakewon/macrdp/blob/codex/session-display-mobile/docs/session-mobile.zh-CN.md)包含 macOS 27.3 的键鼠授权、旧系统入口、虚拟屏策略、图形设置和安装包校验步骤。

- 隐藏模式缺省开启断开锁定，尊重已配置的关闭值。锁定后移除虚拟屏仍需单独启用。显式移回窗口也不会自动摘除空屏。
- 日用版默认开启 Progressive。兼容旧版 `DISABLE_PROGRESSIVE`，同一来源中的 `ENABLE_PROGRESSIVE` 优先。开启 UDP 多传输本身可以共存。启用 UDP 视频迁移时暂时停用 Progressive，保留偏好，原因见[上游的传输顺序说明](https://github.com/clintcan/macrdp/pull/379#pullrequestreview-6337101689)。
- [#375](https://github.com/clintcan/macrdp/pull/375)、[#376](https://github.com/clintcan/macrdp/pull/376)、[#377](https://github.com/clintcan/macrdp/pull/377) 已合并。权限恢复、语言和图标沿用主线。中文锁屏说明已有 [#392](https://github.com/clintcan/macrdp/pull/392) 跟进，原 #377 描述已注明自定义“关于”窗口。
