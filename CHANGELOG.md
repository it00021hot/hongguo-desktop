# 更新日志

面向用户的变化记录，**最新版本在最上**。每版按 ✨ 新增 / ⚡ 优化 / 🐛 修复 分类，没有内容的分类不写。

## 发版约定

- 每个版本发 tag 前先补上本文件对应 `## [x.y.z]` 段落，作为 GitHub Release 说明素材
  （NSH 桌面发版流程提取对应版本段落，校验全部桌面产物后正式发布；应用内自动安装尚未接入）。
- 只写用户可感知的变化：新功能、行为改进、修掉的问题。重构、依赖升级、纯文档不进这里
  （对用户有可感影响才提一句）。

## [0.10.13] - 2027-01-02

### 🐛 修复

- 修复晚间高峰时段独立播放页切集变慢：下一集预取不再被首页候选预算关闭，切集前照常预热下一集。
- 修复手机独立播放页视频位置偏下：去掉顶部「播放」标题栏，视频全屏居中，左上角补返回按钮。

English: Fixed slow episode switching on the standalone player during evening peak hours (next-episode prefetch is no longer disabled by the home-feed budget), and fixed the on-phone standalone player sitting too low by removing the top title bar and adding a back button at the top-left.

## [0.10.12] - 2027-01-01

### ⚡ 优化

- 对齐官方签名会话节奏：签名令牌按有效期定期向服务端续换，长时间播放和后台预取不再一直沿用同一张旧令牌。

English: Aligned the signing session cadence with the official app: the signing token is now refreshed periodically before it expires, so long playback and background prefetch no longer keep reusing one stale token.

## [0.10.11] - 2027-01-01

### 🐛 修复

- 修复连续播放约 10 分钟后下一集取流返回空内容、画面卡住的问题：取流空响应时自动改用仍可用的取流通道，长时间连播不再中断。

English: Fixed playback stalling after about ten minutes of continuous watching, when the next episode's stream request returned an empty response; the client now falls back to the still-available stream endpoint so long binge sessions continue.

## [0.10.10] - 2026-12-31

### 🐛 修复

- 修复播放中偶发突然切到其他剧：不再因取流空响应自动更换匿名播放设备身份；设备注册事件不再误清空首页频道列表，当前播放剧和进度保持稳定。
- 修复连续播放时下一集取流空响应：预热成功/未命中现在有明确日志；预热按官方片尾窗口触发，首页换剧候选按动态预算预取，不再用非官方的无条件等待或额外批量重试。
- 修复画面停止推进且没有提示：续填任务中止会明确标记未完成，不再误报“填充完成”；当前流切换后，仍有播放器读者等待的保留流会自动恢复续填，不再静默卡住。

English: Fixed unexpected series switching during playback by removing automatic mid-playback anonymous device rotation and separating account identity from device registration events. Next-episode preheating now follows the official tail-window trigger and policy-governed in-flight wait behavior with explicit success/miss diagnostics. Partial fills during source switches are no longer reported as completed, and retained streams with waiting readers resume automatically instead of freezing silently.

## [0.10.9] - 2026-12-31

### ✨ 新增

- 手机号登录支持国家/地区区号选择，并补齐境外号码短信通道；平台要求滑块验证时，会引导使用官方红果 App 获取验证码后回来登录。
- 首页换剧候选按官方动态预算提前批量预取，再并发预取媒体头；高峰档按官方策略暂停候选预取，低峰和常态档自动恢复。

### ⚡ 优化

- 手机端对齐官方 7.5.1.32 体验：顶栏居中、频道标签间距优化、播放信息层与内联简介、binge 播放返回栏显示剧集号。
- 移除「年度大赏」入口与页面；完善 HDR/SDR 展示判断与移动端播放体验。
- 下一集预取恢复官方片尾窗口触发，并保留片尾解码器预热与自动切集。

### 🐛 修复

- 默认关闭“窗口不可见时暂停播放”；已有用户显式开启的设置保持不变。
- 后台预取不再因首页切剧或视图重建被中止，避免刚切中的候选剧重新冷取流。

English: Released 0.10.9 with international area-code phone login and official App verification guidance, official-style dynamic feed candidate prefetch with off-peak budget handling, mobile UI alignment for 7.5.1.32-era layout and binge navigation, HDR/SDR presentation fixes, and disabled-by-default background pause behavior. Existing explicit settings remain unchanged.

## [0.10.8] - 2026-12-25

### 🐛 修复

- 在线取流改为官方 APK 使用的签名路径，不再先发送实测长期返回空响应的便携 V5 请求；单集、批量与预取均直接复用官方签名通道，减少无效等待和回退。
- 修复自动切集片尾停住：漏掉续填信号的当前流会自动恢复填充，预取失败也不再误换正在播放的匿名设备身份。

English: Online playback now uses the signed request path used by the official APK instead of first trying the portable V5 endpoint that returned empty responses in repeated real-device tests. Episode transitions recover lost fill signals automatically, and background prefetch failures no longer rotate the identity used by the playing episode.

## [0.10.7] - 2026-12-25

### 🐛 修复

- 修复后台预取偶发失败时误切换匿名设备身份的问题。预取失败只影响预取本身，不再打断正在播放的剧集。
- 修复预取流在自动切集交接时漏掉续填、片尾反复等待超时的问题。当前集读取受阻且没有填充任务时，会自动恢复续填。

English: Fixed background next-episode prefetch failures mistakenly rotating the anonymous device identity during playback. Also fixed lost resume signals when a prefetched stream is promoted during handoff: a blocked current reader now automatically resumes an idle incomplete fill.

## [0.10.6] - 2026-12-24

### 🐛 修复

- 修复部分用户打开软件或起播时提示「服务器没有返回内容，请稍后再试一次」的问题。当前播放身份被官方静默拒绝时，客户端会自动重新注册匿名设备身份并重试当前播放，保留账号登录、历史、收藏、下载和设置。
- 修复上游下线或重排分集后，部分剧集一直无法播放的问题。取流失败时会自动刷新最新分集列表并清理过期映射，再使用当前有效的集数重试。

English: Fixed "the server returned no content" errors on startup or playback for some users. When the official playback service silently rejects the current anonymous device identity, the app now registers a new anonymous identity and retries the current playback while keeping the signed-in account, history, favorites, downloads and settings. Also fixed episodes that stayed unplayable after the provider removed or renumbered episodes: the app now refreshes the episode list, replaces the stale mapping and retries with the current episode IDs.

## [0.10.5] - 2026-12-23

### ✨ 新增

- 发现新版本时，启动后会自动弹窗展示版本号和更新说明，可直接下载并安装更新；点「稍后」后同一版本不再重复提示。

### 🐛 修复

- 修复自动切换下一集时预取未走新版取流通道，导致片尾出现黑屏和「缓冲中…」的问题；现在会提前准备下一集并平滑衔接。

English: Added an update prompt on startup when a new version is available. It shows the release notes and lets you download and install the update directly; choosing "Later" hides the prompt for that version until a newer one is released. Also fixed black screens and buffering notices at the end of an episode by preparing the next episode through the updated prefetch channel.

## [0.10.4] - 2026-12-17

### 🐛 修复

- 修复从「我的 → 预约 → 待上线」点进未上线短剧时，详情页标题与封面空白、提示「视频处理失败」且不显示预约按钮的问题；现正常显示封面、标题、简介与「即将上线」「预约/取消预约」。
- 修复未上线或未定档的短剧从其它入口进入详情页时被当作已上线剧集处理、出现分集报错的问题。

English: Fixed the broken detail page when opening an un-aired drama from the Reservations list: cover, title, synopsis and reservation actions now display correctly. Also fixed un-aired or undated dramas opened from other entries being treated as live series and showing episode errors.

## [0.10.3] - 2026-12-16

### 🐛 修复

- 修复 0.10.2 播放一段时间后或重启后再次出现无法取流、一直转圈或服务器未返回内容的问题。播放取流迁移到新版接口与便携 V5 签名，旧签名通道仅作回退。

English: Fixed playback failures returning after a short time or after restarting 0.10.2. Playback now uses the updated mobile endpoint and portable V5 signing, with the previous channel kept only as a fallback.

## [0.10.2] - 2026-12-16

### 🐛 修复

- 修复 0.10.1 无法播放、一直转圈或提示服务器未返回内容的问题。适配更新后的取流与分集接口；正式版旧设备档案升级后会自动重新注册，账号、观看历史、收藏和追剧数据保留。
- 修复部分剧集详情刷新后已有分集或元数据丢失、集号重复的问题；网络中断时保留真实错误并继续重试。
- 修复部分 Windows 设备进入无边框全屏时画面亮度异常的问题。

English: Fixed playback failures and empty responses after the upstream API update. Existing installations automatically obtain a fresh device identity while keeping accounts, history, favorites and followed series. Also fixed series metadata loss/duplicate episodes and abnormal SDR brightness in borderless fullscreen on some Windows devices.

## [0.10.1] - 2026-12-11

### 🐛 Windows 修复

- 修复部分剧集封面无法显示的问题。系统无法读取常见的 HEIC 封面时，番果会使用内置解码器。
- 修复部分 HEVC 视频打开后黑屏的问题。系统播放器未能识别画面尺寸时，番果会自动切换到内置解码器。
- 修复在首页连续切剧时，新视频可能一直黑屏的问题。
- 修复部分分段视频无法起播，或拖动进度条后画面不更新的问题。

> **更新提醒**　0.10.1 沿用 0.10.0 的 NSH 0.9.0 框架。本次播放修复尚未在 Windows 真机上完整验证。如果你仍在使用 0.9.7 且更看重稳定性，建议暂缓升级。

从 0.7.0 或更早版本升级需手动下载安装。迁移旧版数据前，请先备份并参照 [README 迁移说明](https://github.com/it00021hot/hongguo-desktop#旧版数据)。

**Windows fixes**　The built-in decoder now handles common HEIC covers when Windows cannot open them. It also takes over when the system player cannot determine the picture size of an HEVC video. This release addresses black screens when scrolling through recommendations and playback or seeking issues with segmented videos.

This release still uses NSH 0.9.0. The playback fixes have not yet been fully verified on physical Windows devices. If you prioritize stability and are running 0.9.7, consider waiting before upgrading. Users on 0.7.0 or earlier must install manually. Back up your data before following the migration guide above.

## [0.10.0] - 2026-12-11

> **更新提醒**　这次将界面框架从 NSH 0.7.2 大幅升级到 0.9.0，可能会遇到尚未发现的问题。如果你更看重稳定性，建议暂时留在 0.9.7，等后续修复版本再更新。

### ⚡ 优化

- 统一浅色和深色主题下删除按钮的颜色与交互反馈。下拉框打开时有明确提示，按 Esc 可关闭并将焦点还给触发按钮。

### 🐛 修复

- 修复「上一集」不可用时在播放器控制条上显示白色方块的问题。
- 修复 Windows 上部分视频在片尾音轨比视频轨更长时短暂黑屏的问题。视频轨播放完毕后会保留最后一帧，直到播放结束。

从 0.7.0 或更早版本升级需手动下载安装。需要迁移旧版数据时，请先备份并参照 [README 迁移说明](https://github.com/it00021hot/hongguo-desktop#旧版数据)。

**English update notice**　This release substantially upgrades the UI framework from NSH 0.7.2 to 0.9.0 and may introduce unexpected bugs. If stability is your priority, we recommend staying on 0.9.7 for now and updating after a follow-up release.

Delete controls now have consistent feedback in light and dark themes. Dropdowns visibly indicate when they are open, and Escape closes them and restores focus. Fixed the white background on the disabled Previous Episode button. On Windows, playback holds the last frame when the audio track outlasts the video track. Users upgrading from 0.7.0 or earlier must install manually. Back up your data before following the migration guide above.

## [0.9.7] - 2026-12-03

### ⚡ 优化

- 优化在线播放的取流与预取流程，改善部分剧集无法开始播放的问题。

English: Improved online stream selection and prefetching to help some episodes start playing.

## [0.9.6] - 2026-12-01

### 🐛 修复

- 修复点选部分剧集时取流失败的问题（如《别人御兽，我御天使第五季》第 142 集）。
- 修复预取内容转为正在播放时，剩余视频数据偶尔没有继续加载的问题。
- 移除非输入控件的键盘焦点边框，保留搜索等输入框的焦点提示。

English: Fixed playback startup for some episodes and a race that could stall play after prefetch. Removed focus borders from non-input controls while keeping input focus indicators.

## [0.9.5] - 2026-11-30

### 🐛 修复

- 修复 Windows 播放分轨视频时，拖动进度或跨分段后音画不同步的问题（如《京城大状师》）。

English: Fixed audio/video sync when seeking or crossing segment boundaries in split-track videos on Windows.

## [0.9.4] - 2026-11-30

### ✨ 新增

- 下载页新增「本地视频」，使用与首页相同的播放器。支持进度拖动、倍速，以及切换同目录的上一个或下一个视频。

### ⚡ 优化

- 大文件播放的读取按需进行，减少构建样本索引的开销。

### 🐛 修复

- 修复《京城大状师》等分轨剧集无法打开的问题；优化 macOS 和 Windows 的段间音画衔接，并修复 Windows 暂停拖动后画面和时间不刷新的问题。
- 修复 macOS 搜索框提示文字重叠，以及 Windows 文件选择器不能可靠依附当前窗口的问题。

English: Downloads now includes Local Videos, using the same player as Home. Reduced large-file indexing overhead. Fixed opening split-track episodes such as 京城大状师, improved segment transitions, and fixed paused seeking on Windows. Also fixed overlapping search placeholder text on macOS and Windows file picker ownership.

## [0.9.3] - 2026-11-29

### 🐛 修复

- 自动切集时显示下一集已知总时长，避免进度短暂显示为 `00:00 / 00:00`。
- 本地历史不会再被空封面覆盖；本地剧集档案仍有封面时，可补回历史里的空封面。
- 取消收藏后会回查结果，区分已移除、未移除和待核实，不把回查失败直接报成删除失败。

English: Episode transitions show the next episode’s known duration. Local watch history preserves known covers and recovers missing ones from local series data. Removing favorites now distinguishes confirmed removals, retained items, and results that could not be verified.

## [0.9.2] - 2026-11-28

### ✨ 新增

- 登录支持扫码，保留手机号登录。
- 可指定启动页面，也可恢复上次停留的页面。

### ⚡ 优化

- 优化大量收藏和个人片库的加载，统一筛选按钮和短时操作提示。

### 🐛 修复

- 修复 Windows 搜索建议无法点击、预约取消与个人片库多选处理不一致，以及部分偏好设置重启后丢失的问题。

English: Added QR login alongside phone login and configurable startup navigation. Improved large personal-library lists and standardized action feedback. Fixed Windows search suggestion clicks, reservation and batch actions, and preferences not surviving restart.

## [0.9.1] - 2026-11-27

### 🐛 修复

- 修复下载任务较多时底部批量操作栏被挤出窗口的问题。任务列表在可用区域内滚动，表头和操作栏保持可见。

English: Fixed long download task lists pushing the bottom batch-action bar out of the window. The list scrolls within the available space, keeping the header and action bar visible.

## [0.9.0] - 2026-11-27

### ✨ 新增

- 收藏页支持收藏夹管理，可创建收藏夹、设置公开状态，以及批量移入或移出短剧。
- 新剧日历增加筛选选项，已登录用户可在「关注」流中连续观看所关注的内容。

### ⚡ 优化

- 缩小 Windows 安装器、便携包和两种 macOS 架构的安装包。
- 推荐流按服务端分页加载，观看记录仍可用于恢复播放进度。

### 🐛 修复

- 修复桌面版点击空白处后控件焦点框滞留的问题，保留 Tab 键导航。
- 修复片尾快进后不自动切集、从观看历史恢复到错误分集，以及本地播放清晰度显示为 0P 的问题。
- 在线播放缓存失效后可重新取流并从当前分集进度恢复，避免连播预取干扰正在播放的分集。
- 修复 Windows 下的播放重绘和部分海报色彩异常。仅提供 ByteVC2 来源的分集也可下载归档。

从 0.7.0 或更早版本升级需手动下载安装。需要迁移旧版数据时，请先备份并参照 [README 迁移说明](https://github.com/it00021hot/hongguo-desktop#旧版数据)。

English: Manage collection folders, filter the new-release calendar, and watch followed content in a continuous feed. Windows and macOS packages are smaller. Recommendations load in pages from the server, and watch history restores playback progress. Fixed lingering focus rings after a background click, end-of-episode seeking and autoplay, wrong-episode resume, and incorrect local resolution labels. Online playback can recover from stale stream cache entries. Fixed Windows redraw and poster color issues and added download support for episodes with only a ByteVC2 source. Upgrading from 0.7.0 or earlier requires a manual install.

## [0.8.9] - 2026-11-26

### ✨ 新增

- 主题切换「跟随系统」新增专属太阳光芒 `A` 图标，与浅色/深色图标清晰区分。

### ⚡ 优化

- 优化应用失焦后的播放器交互：鼠标移入可见播放器窗口时即可直接唤出播放控件。
- 未登录状态下隐藏首页/推荐流顶部的「关注」频道，仅登录后显示。

### 🐛 修复

- 修复 Windows 端获取宿主窗口句柄失败导致 `exposed=false`、画面静止无法播放的问题。
- 修复 macOS 老板键隐藏窗口后，手动从 Dock 或菜单点出窗口仍停留在暂停状态的问题。
- 修复连播提前预备下一集时，当前在播流偶发被缓存预算逐出导致「视频播放失败，请重试」的问题。
- 修复 CDN 请求错误与诊断日志导出时可能残留播放直链查询参数的问题。

English: Added a dedicated Sun+A icon for System theme mode. Improved player usability by allowing mouse hover to reveal playback controls even when the window is inactive, and hid the Following feed tab while signed out. Fixed Windows window host lookup causing `exposed=false` playback stalls, synced boss-key unhide state when restoring the window manually on macOS, protected the currently playing stream from budget eviction during next-episode staging, and stripped query parameters from CDN error logs and diagnostic exports.

## [0.8.8] - 2026-11-25

### ✨ 新增

- 新增脱敏运行日志（`app.log`）与崩溃记录（`crash.log`），并在「设置 → 问题反馈与诊断」提供一键提交 GitHub Issue、复制诊断日志与打开日志目录入口。

### ⚡ 优化

- 优化连续播放切集与切剧时的画面衔接稳定性，修复尾帧过渡异常、缓冲提示时机及超时重试体验，播放失败点击重试会刷新失效直链并清理卡住的流缓存。
- 设置页状态提示固定展示在顶部区域，无需滚动到底部即可查看各设置项操作反馈。

### 🐛 修复

- 修复 Windows 后台窗口生命周期误判导致无法播放黑屏的问题，并补充输出色彩模式协商日志以排查部分设备偏白异常。
- 修复未登录状态下观看历史云端上报触发限流后仍反复请求的问题。

从 0.7.0 或更早版本升级需手动下载安装。需要迁移旧版数据时，请先备份并参照 [README 迁移说明](https://github.com/it00021hot/hongguo-desktop#旧版数据)。

English: Added redacted runtime diagnostic logs (`app.log` / `crash.log`) and a feedback & diagnostics section in Settings with one-click GitHub Issue reporting, log copying, and log folder access. Improved episode/series transition smoothness and network timeout/retry handling (clearing stale stream & play URL caches on retry), and pinned the Settings status banner at the top. Fixed Windows window lifecycle detection causing black-screen playback failures, added output color mode negotiation logs, and added rate-limit backoff for signed-out watch history syncing. Install manually when upgrading from 0.7.0 or earlier, and back up your data before following the legacy migration instructions.

## [0.8.7] - 2026-11-25

### ⚡ 优化

- 全屏（桌面）或横屏（手机）播放时，Windows、macOS、iOS、Android 都会阻止系统休眠。

### 🐛 修复

- 修复观看历史删除后一直停在「删除中」的问题；未登录时只删除本机记录。

从 0.7.0 或更早版本升级需手动下载安装。需要迁移旧版数据时，请先备份并参照 [README 迁移说明](https://github.com/it00021hot/hongguo-desktop#旧版数据)。

English: Full-screen playback on desktop or landscape playback on phones keeps the display awake on Windows, macOS, iOS, and Android. Deleting watch history no longer gets stuck on “Deleting”; signed-out users only remove local records. Install manually when upgrading from 0.7.0 or earlier, and back up your data before following the legacy migration instructions.

## [0.8.6] - 2026-11-25

### ⚡ 优化

- 切集和首页切剧时保留当前画面，下一集或下一剧首帧就绪后交叉淡入，避免黑场和「加载中」闪烁。
- 全屏播放时阻止系统休眠。

### 🐛 修复

- 修复确认框关闭后仍执行确认回调的问题。
- 修复 Windows 原生同画布合成与呈现反馈，并补齐输出色域启动选项。

从 0.7.0 或更早版本升级需手动下载安装。需要迁移旧版数据时，请先备份并参照 [README 迁移说明](https://github.com/it00021hot/hongguo-desktop#旧版数据)。

English: Switching episodes or series on the home feed keeps the current frame and crossfades when the next source is ready, avoiding a black screen or loading flash. Full-screen playback prevents system sleep. Fixed confirmation dialogs still running their confirm action after being dismissed, and restored Windows native same-canvas composition with the output color mode option. Install manually when upgrading from 0.7.0 or earlier, and back up your data before following the legacy migration instructions.

## [0.8.5] - 2026-11-20

### ⚡ 优化

- 桌面版启动时在后台检查更新。发现新版后，可前往设置下载和安装。

### 🐛 修复

- 修复 Windows 上鼠标点击搜索联想条目无效的问题。

从 0.7.0 或更早版本升级需手动下载安装。需要迁移旧版数据时，请先备份并参照 [README 迁移说明](https://github.com/it00021hot/hongguo-desktop#旧版数据)。

English: The desktop app checks for updates in the background at launch. Download and install available updates in Settings. Fixed mouse clicks on search suggestions on Windows. Install manually when upgrading from 0.7.0 or earlier, and back up your data before following the legacy migration instructions.

## [0.8.4] - 2026-11-20

### 🐛 修复

- 修复 Windows 冷启动时推荐页首帧显示尺寸异常的问题。
- 修复 Windows 任务栏显示空白图标的问题，更新包保留已有快捷方式引用的图标。
- 修复排行榜名次数字换行的问题。

从 0.7.0 或更早版本升级需手动下载安装。需要迁移旧版数据时，请先备份并参照 [README 迁移说明](https://github.com/it00021hot/hongguo-desktop#旧版数据)。

English: Fixed incorrect video sizing on first playback after a cold start on Windows, blank Windows taskbar icons, and rank numbers wrapping in the rankings. Install manually when upgrading from 0.7.0 or earlier, and back up your data before following the legacy migration instructions.

## [0.8.3] - 2026-11-19

### 🐛 修复

- 修复 macOS 搜索框粘贴后联想有结果、输入框却仍显示占位提示的问题。
- 桌面普通播放窗口的剧名下方恢复总集数，与当前集号一起显示。

从 0.7.0 或更早版本升级需手动下载安装。需要迁移旧版数据时，请先备份并参照 [README 迁移说明](https://github.com/it00021hot/hongguo-desktop#旧版数据)。

English: Fixed pasted search text disappearing from the macOS search field while suggestions loaded. The normal desktop player shows the total episode count alongside the current episode. Install manually when upgrading from 0.7.0 or earlier, and back up your data before following the legacy migration instructions.

## [0.8.2] - 2026-11-19

### 🐛 修复

- 主窗口、小窗和竖屏窗口分别记住位置与尺寸，重新启动或切回对应模式时恢复。
- 无边框播放时可拖动窗口顶部移动位置。退出无边框后，移动过的位置会在下次启动时恢复。
- Windows 覆盖安装时刷新番果的快捷方式和图标，清理仍指向番果的旧名称快捷方式，保留其他应用的快捷方式和图标缓存。

从 0.7.0 或更早版本升级需手动下载安装。需要迁移旧版数据时，请先备份并参照 [README 迁移说明](https://github.com/it00021hot/hongguo-desktop#旧版数据)。

English: The main, mini, and portrait windows now remember their size and position independently. Drag the top of the frameless player to move it. After leaving frameless mode, the new position is restored on the next launch. Windows upgrades refresh Guava’s shortcuts and icons and remove legacy shortcuts that still point to Guava. Install manually when upgrading from 0.7.0 or earlier, and back up your data before following the legacy migration instructions.

## [0.8.1] - 2026-11-18

### ⚡ 优化

- 升级内置 NSH 至 0.6.0；桌面端 `Command-Q` / 应用退出接入退出确认弹窗，更新器支持按当前语言读取多语言发行说明，设置页快捷键录制改用原生按键捕获。

### 🐛 修复

- 修复 macOS 窗口置顶状态下点击其他应用或界面时高层透明窗口误触发「不可见暂停」的问题。

English: Upgraded bundled NSH to 0.6.0, aligned Command-Q quit confirmation, localized updater release notes and native shortcut capture, and fixed false invisible-pause triggers while pinned on macOS.

## [0.8.0] - 2026-11-18

### ✨ 新增

- 桌面端支持在设置中下载更新，校验完成后点击「立即更新」自动安装并重启，保留当前设置与登录状态。
- 0.7.0 及更早版本需要手动安装一次本版本，之后可使用应用内自动更新。旧版数据仍不自动迁移，迁移前请备份，见 [README 迁移说明](https://github.com/it00021hot/hongguo-desktop#旧版数据)。

English: Desktop updates can now be downloaded, verified, installed and restarted in the app. Install this version manually once when upgrading from 0.7.0 or earlier. Settings and login are retained; legacy data migration remains manual.

### ⚡ 优化

- 统一桌面与移动端导航布局和主题，优化搜索联想、播放器控件与表情输入体验。
- 内嵌固定签名材料，干净安装与首次运行无需额外下载签名材料。
- 旧版数据仍不自动迁移；从 0.6.x 升级须手动下载安装，迁移前关闭新旧版本并备份，操作见 [README 迁移说明](https://github.com/it00021hot/hongguo-desktop#旧版数据)。

### 🐛 修复

- 修复 Windows 视频播放的色彩处理问题。
- 修复 Android 音轨负预卷时间导致的播放失败。

English: Unified navigation and themes, improved search/player/emoji interactions, bundled signing material, and fixes for Windows video colors and Android audio preroll. Legacy data migration remains manual; back up before migrating.

## [0.7.0] - 2026-11-17

### ✨ 新增

- Windows、macOS 桌面端切换为 NSH 原生界面，使用新的“番果”图标与原生托盘菜单。
- Windows 安装与卸载界面使用简体中文，桌面、开始菜单和卸载列表统一显示“番果”。

### ⚡ 优化

- 新版本使用独立数据目录，默认不迁移旧版数据。关闭新旧版本并备份后，可将旧 `hongguo.db` 复制到新目录并改名为 `guava.db`；默认路径和旁路日志处理见 [README 迁移说明](https://github.com/it00021hot/hongguo-desktop#旧版数据)。
- 0.6.x 升级到 0.7.0 需手动下载安装；新版“检查更新”读取 GitHub 发布版本并打开下载页，不再依赖旧 Tauri 更新清单，也不自动安装。
- 优化视频解码队列、帧缓冲与 GPU 资源复用，按设备可用并行度分配解码线程预算。
- 网络不稳定时等待一定的压缩数据储备再恢复播放，减少频繁播放、缓冲交替。
- 恢复推荐流后续剧目预取，遵循时段、数量和字节预算，优先保障当前播放。

### 🐛 修复

- 修复已看完集数重播时被跳过、重启后手选清晰度丢失，以及关闭后台暂停后仍偶发暂停的问题。
- 修复纯文字搜索联想误入详情、弹幕表情显示不完整及窗口关闭时缺少退出确认的问题。
- 修复切集时旧解码会话未及时释放造成的起播阻塞，停用后归还线程预算并清理待呈现帧。

English: NSH desktop UI, new Guava icons and tray menu, Chinese Windows installer, playback resource and buffering improvements, and fixes for replay, saved quality, background playback, search suggestions, emoji clipping and quit confirmation.

## [0.6.6] - 2026-11-11

### ✨ 新增

- Windows、macOS 支持 ByteVC2 直接播放，支持在线播放、本地文件、拖动进度、倍速及画质增强。

### ⚡ 优化

- 简化启动流程，首次使用自动完成设备注册，已有设备资料继续复用，减少启动等待与重复注册。
- 完善自动清晰度策略，根据手选记忆、媒体缓存及服务端规则选档，并保留切集后的清晰度记忆。
- 刷剧预缓存按时段、网络及服务端配置动态调整，复用已有媒体缓存。
- 完善观看历史、进度上报及切集、切剧、续播行为。

### 🐛 修复

- 修复部分剧集取流空包、新设备无法播放等问题。
- 修复点击“自动”后按钮和勾选状态不更新；悬停可查看实际生效的清晰度。
- 修复已下载剧集干扰在线清晰度选择、切清晰度进度回跳的问题。
- 修复切剧时旧视频声音残留、渐进播放遮罩不消失，以及 Windows 部分设备兼容播放失败的问题。

## [0.6.5] - 2026-11-05

### 🐛 修复

- **macOS 红绿灯**：启动亮窗、缩放窗口或从别的应用切回来后不再跳回标题栏顶部；三颗灯与顶栏后退 / 前进 / 侧栏钮垂直同轴，左侧内距加宽到与右侧留白对称（Tauri 壳 + GPUI 壳）

## [0.6.4] - 2026-11-05

### ⚡ 优化

- **连贯顶栏**：顶栏横贯全宽，侧栏改回顶栏下方；收起恢复窄轨，不再为红绿灯撑到 76px

### 🐛 修复

- 顶栏后退 / 前进 / 侧栏钮与红绿灯垂直不对齐

## [0.6.3] - 2026-11-05

### ✨ 新增

- **顶栏导航**：后退 / 前进 / 侧栏折叠，从其它页进推荐播后可原路返回
- **壳层布局**：侧栏通顶（红绿灯落在侧栏顶带），顶栏只盖内容列，双壳一致

### ⚡ 优化

- 界面字号与壳层色板对齐 Codex 密度（14 / 12）；顶栏图标 28 命中盒与红绿灯垂直居中
- 找剧 / 新剧 / 创作者卡片默认进详情，不再误触直接起播
- 弹幕默认开启；macOS 播放缓冲策略更稳，减少周期性重建带来的卡顿感
- 侧栏账户区未登录只保留「我的」入口，去掉旁挂「登录」二字

### 🐛 修复

- 剧评长文换行被裁切
- 顶栏右侧按钮贴边、与红绿灯高低不一
- 取流主通道无可用流时未继续回退备用通道

## [0.6.2] - 2026-11-04

### ✨ 新增

- **手机 / 窄屏播放器对齐官方**：竖屏信息流控件、横屏全屏播映壳、弹幕发送与 IME 顶起；Android 横屏锁向经壳桥同步
- **Android 平台硬转码**：无硬解机自动走 MediaCodec 兼容播放，不再依赖 adb 手工开软解

### ⚡ 优化

- **兼容播放更快更省**：兜底转码改为 Playback 档（约 720p + 轻码率），产物独立缓存；兼容缓存滚动只留约 3 集，避免磁盘被转码文件撑满
- **连播内存更稳**：流缓冲按块惰性分配，计划占用入账并丢掉密文双份；长会话实测 RSS 横盘、不再随切剧只涨不降
- 无 HEVC / Android 软解机：起播前主动转兼容，去掉先黑屏再等探测的等待
- Windows 无硬编时正式走软编回落；兼容转码进阻塞池，不再长时间占满异步工作线程

### 🐛 修复

- 兜底转码完成提示秒数虚高约 10 倍
- Android WebView 改倍速后切集被打回 1×：进程内镜像，不依赖常缺失的 ratechange
- macOS 安装脚本：适配系统自带 bash 3.2；装完核验隔离标记已清除，并提醒勿用浏览器直接下 DMG

## [0.6.1] - 2026-11-03

> v0.6.0 已打 tag 但发版 CI 未出安装包；本版一并首发其内容，并从 0.5.12 升级时可在本段看到全部变化。

### ✨ 新增

- 播放页左上角新增**「返回」**：从历史 / 搜索 / 榜单 / 追更进入播放后一键回到来源页，不再只能停在推荐流
- 取流失败页**持续自动恢复**：失败后自动重试不再有次数上限（前 4 次按 2/5/10/15 秒快节奏，之后 30 秒一拍长期陪跑），页面常驻显示重试进度，服务端恢复即自动续播，无需手动点击

### ⚡ 优化

- **播放稳定性大幅提升**：自动预热观看环境，连续观看不再依赖频繁切换设备
- **设备身份自动自愈**：服务端取流资格按注册发放且存在拒发阶段——应用现在会后台对照探测（注册验证设备能取到流才换档），身份失效自动换新，全程无感、无需手动删除数据；换档时提示并自动续播
- **注册机型指纹池化**：新注册与身份自愈从 10 款常用安卓真机指纹（小米 / Redmi / vivo / iQOO / OPPO / 一加 / 荣耀 / 三星）按设备随机抽取，不再全量共用同一机型指纹
- 切换设备频率大幅降低，保护 IP 不受影响
- 取流失败时如实显示服务端返回的原因（此前一律笼统显示「取流未命中」）；预取失败全量留痕，便于排查

### 🐛 修复

- **窗口贴左下角重启后下移出屏、再开位置被重置**：启动恢复的尺寸/位置是异步入队的，未显示时取样会把中间态写进记忆；越界后又被「必须完整在工作区」整份丢掉。改为未显示不落盘，恢复时越界只钳回可见
- **在线播放大面积失效**：修复后连续观看不再中断，无需手动重试
- 登录后播放仍受限：登录凭据现在正确生效
- 取流失败后自动换设备若注册未成功，不再误锁约 3 分钟才能再试，可继续累计失败并尽快重试
- 换设备后仍可能沿用旧预取流地址导致「看似成功却播不动」：换档时清空预取缓存，下次取流走真实网络
- GPUI 壳在换设备完成后：若正停在播放失败页，自动提示并重试起播（与 Tauri 壳对齐）
- 搜索 / 榜单 / 追更等入口点开的剧闪一下就跳到推荐流第一部：外部点名的目标剧现在稳定钉住播放
- macOS 点击「更改目录」等弹出文件夹选择后整个窗口卡死不动：已修复

## [0.6.0] - 2026-11-03

> 已打 tag，发版 CI 失败未出安装包；用户可见内容见 [0.6.1](#061---2026-11-03)。

## [0.5.10] - 2026-11-02

### 🐛 修复

- 自动连播刷剧时偶发**莫名切到别的剧第 1 集**：推荐流每约 5 分钟定期换批，与「在播不动」的保护逻辑相互打架，在播的剧被推荐流头部的剧顶掉——已改为在播的剧始终钉住列表最前，刷多久都不会被拽走
- 切换到另一部剧时整页报错「页面出错了」：换剧与上述保护逻辑冲突引发渲染循环，已修复
- 滚轮切剧在开头几部剧之间来回打转：保护机制误把用户切剧当成程序性错位，已放开

### ⚡ 优化

- 同剧切集的观感：改为快速暗场过渡（画面淡出 → 短暂黑场 → 新一集淡入），不再有「画面定住一下再跳」的卡顿感

## [0.5.9] - 2026-11-01

### ✨ 新增

- 画质增强：控制栏「✨」面板内 **Anime4K 2× 超分**与**可调锐化**两个独立开关，可叠加使用（Anime4K 放大后画面偏软，叠加锐化更透亮）；只增强播放画面，下载文件保持原画；显卡不支持或处理持续过慢时自动恢复原画

## [0.5.8] - 2026-11-01

### 🐛 修复

- 无法播放的问题：服务端取流通道整体迁移、旧接口全部失效，已按最新官方实流逐字段对齐，播放恢复
- 部分设备更新后仍持续无法播放：旧版本注册的设备身份不被新通道认可，本次对齐注册身份口径；存量设备会在更新后**首次启动自动完成身份换新**（旧身份自动备份），无需任何手动操作
- 详情 / 推荐 / 排行榜接口对齐官方最新实流形态，偶发空数据的问题收窄

### ⚡ 优化

- 断网导致的注册与身份修复失败，网络恢复后自动继续，无需重启应用
- 窗口位置记忆更可靠：只有上次位置完整落在当前屏幕内才恢复，否则回默认落位，不会再出现窗口跑到屏幕外找不回

## [0.5.7] - 2026-10-27

### ✨ 新增

- 表情面板对齐官方四档（官方表情 / emoji / 第三方 GIF / 我的收藏），GPUI 壳与网页壳行为一致；评论可带表情图发送，收藏的表情进「我的收藏」
- 设备全自动注册：全新安装或设备失效时启动后台自动完成注册与换档，无需手动操作；未注册也能直接浏览推荐、搜索与详情

### ⚡ 优化

- 播放只留系统播放器一条路线：自研播放引擎与「切回自研引擎」开关整体移除，安装体积与代码面进一步收窄；播放行为与上一版系统播放器一致
- 设备注册口径对齐官方最新客户端：注册成功率与播放取流可用性更稳
- 弹幕改用官方 30 秒滚窗协议，随播放进度逐窗拉取，热剧弹幕多时不再整集等待
- 非当前集只缓存开头一段，连续看剧内存更平；找剧 / 历史 / 排行榜 / 新剧接入虚拟列表，长列表滚动更顺
- GPUI 壳找剧 / 详情 / 评论页布局对齐网页壳，控制栏交互三处修正

### 🐛 修复

- Windows 切集瞬间闪黑
- 弹幕 / 评论 / 剧评里的表情图发糊；弹幕表情图被错误换行
- 表情搜索空关键词出现无结果网格
- GPUI 非首页启动误触信息流冷启动自动开播；封面解码与逐出丢纹理三处问题

## [0.5.6] - 2026-10-23

### ✨ 新增

- macOS 与 Windows 默认改用系统播放器（AVPlayer / Media Foundation）：CPU 占用与功耗明显下降，倍速、跳转、音画同步交给系统保证；可切回自研引擎
- 缓存自动清理：设置里可配缓存占用上限（MB）与保留周期（1/3/7/30 天），后台每小时自动清最旧的封面缓存；手动「清理缓存」不变
- GPUI 控制栏窄窗响应：窄窗口自动折叠弹幕发送框，图标一个不裁；发送框点「笔」钮浮层输入

### ⚡ 优化

- 弹幕滚动对齐屏幕刷新节拍，彻底去掉一顿一顿的滚动感
- 暂停再播放不再出现「画面卡住、声音继续」；切换全屏/正常等播放模式画面跟随更流畅
- 系统后端冷切集中位 37ms、加载条首帧即灭；已看完的剧直接跳下一部，不再空起播
- 长跑连播内存走平：Windows 切集复用解码器、流缓存预算收敛（768MB → 48MB/路）

### 🐛 修复

- 评论框 @小果AI 点候选即闪退
- 选集浮层系列剧 tab 的季卡封面不显示（含正在播的当前季）
- macOS 小窗仍显示红绿灯、多出关闭按钮；小窗拖动后单击暂停失效
- 拉伸窗口时视频边缘白线/浅色缝；竖屏窗口画面被裁剩中间一条（回归等比缩放）
- 表情面板误触暂停；选表情后输入框直接显示表情图而非 `[微笑]` 文案

## [0.5.5] - 2026-10-20

### ✨ 新增

- 记住窗口位置与大小（双壳）：常态/小屏/竖屏三种形态各记各的几何——拖动/缩放后重开还原，切形态互不覆盖，再进小屏或竖屏回到上次的位置与大小；最大化/全屏/最小化等瞬态不覆盖记忆
- 连播预取档位放开到 0–10；沉浸流按档位预铺后续剧（各取开头一段），快滑换剧更快

### ⚡ 优化

- 快速合并保留逐集 edit list（跳过 AAC priming / 视频起始偏移），长剧拼接不再越播越偏
- 取流卡住时约 10 秒无新字节即报错重试，不再等近两分钟；探测请求也有 15 秒上限
- 无 HEVC 机型的兼容预转固定只铺下一集，预取档位调到 10 也不会整集转码 10 集

### 🐛 修复

- GPUI 竖屏播放期间窗口几何被误记成常态窗口：竖屏中退出程序后，常态窗口的位置/大小记忆丢失、重开回默认尺寸
- GPUI 启动加载中误显示「重试」按钮，正常拉取首屏时看起来像启动失败
- GPUI 记住的窗口小于默认尺寸（如 900×600）时重开被重置回 1280×840

## [0.5.4] - 2026-10-17

### 🐛 修复

- 首页续播错乱（未登录）：误把云端设备级记录当观看历史，命中看过的剧一律回第 1 集——现在按登录态取历史（未登录用本机记录），续播与「最近看过」排头恢复正常
- 观看进度跨端差一集：云端集号基准对齐官方协议，与官方 App 互相同步进度不再错位

## [0.5.3] - 2026-10-17

### ✨ 新增

- 排行榜「月榜」（榜单历史）：必看榜 / 收藏榜 / 臻果榜等可切换历史月份，选项随服务端下发
- 排行榜新增追更榜；演员榜的剧星榜 / 星光榜随服务端选项表自动可用

### 🐛 修复

- 排行榜滚动加载错乱（越滚越乱、中间缺一截）：翻页参数按官方协议逐字段校正（续载标记 / 已看排重），后端改为会话累积窗口应答，重复翻页、中途切榜再回来都不会再跳档
- 排行榜名次错乱（翻几页名次跳回 1、出现两个同名牌）：名次改为按列表位置连续编号，不再使用服务端的页内位次
- 筛选面板选项补齐：与官方逐行逐项对齐（含漫剧画风行、长尾题材项）

## [0.5.2] - 2026-10-16

### 🐛 修复

- 未登录观看历史整页「未知剧集 / 共-集」：记录接口的展示元数据（剧名/封面/总集数）因前后端契约形状错配被静默丢弃，改回嵌套同形；已落库的空行在历史页自动用剧档案回填显示
- 首页快滑会留下「看到第1集 00:00」的噪点行：起播不足 5 秒不再进观看历史（对齐官方 5 秒首报节奏）

## [0.5.1] - 2026-10-16

### ✨ 新增

- 切集 / 换清晰度「末帧定格」过渡：上一集最后一帧渐隐、接下一集首帧，不再闪剧集封面

### ⚡ 优化

- 追更新集立即进选集：集数列表在线现拉（失败回落本地快照），不再被缓存钉在旧集数
- 换剧预取纳入「连播预取集数」设置（0 = 关闭），流缓存保留预算 512MB → 768MB
- 查询缓存统一 10-30 秒抖动过期，同批挂载不再集体重拉；账号信息改为长效缓存
- 竖屏窗口按热门手机比例（9:19.5），不再出现矮胖竖条

### 🐛 修复

- 竖屏窄条下顶栏分类标签与窗口按钮重叠
- 调高下载并发不立即生效：要等某一集下完才补派新任务
- 设置页滑条推到最大时滑块顶不到轨道右端

## [0.5.0] - 2026-10-16

### ✨ 新增

- 竖屏播放：窗口收窄成竖条，竖屏剧满高无黑边；控件对齐小屏紧凑条，默认尺寸不超工作区七成高（对齐官方竖屏形态）
- 追更：剧详情 / 互动栏一键追更（仅连载中的剧），出新集弹系统通知，追更页聚合更新
- 评论区 @小果AI：输入 @ 呼出候选，问剧情 AI 会回（#9）
- 老板键支持全局快捷键，应用在后台也能一键隐藏，并与播放快捷键做冲突检测（#4）
- 连播预取集数可配置（#6）
- 转码 / 封面缓存目录可自定义，不再写死在数据目录
- 剧详情页展示出品方与演职员，点击直达其作品
- 沉浸流底部「观看完整短剧 · 全 N 集」横条：一键锁定本剧连播

### ⚡ 优化

- 播放入口统一回首页沉浸流，选中剧后滚轮 / ↑↓ 即切集
- 起播与切剧取流更快：流头部预读开 4MB 窗，串行请求从 2-4 趟并成 1-2 趟
- 小屏与竖屏共用同一套紧凑控制条：倍速挪到右侧（不再紧贴时长），去掉与退出重复的关闭钮

### 🐛 修复

- 输入法打拼音时光标画进拼音中间（@ 提及 / 表情之后打字必现）
- 点全屏按钮无反应（macOS 上元素全屏永不生效，全屏改走窗口级）
- 追更按钮完结 / 连载判定颠倒：已完结剧不再显示追更入口

## [0.4.5] - 2026-10-15

### ✨ 新增

- 首页顶栏分类（推荐 / 漫剧 / 真人剧）改为服务端下发：新增分类、改名、调序自动跟随，不再依赖应用更新

### ⚡ 优化

- 小屏播放去黑边：画面铺满迷你窗，不再上下留黑条
- 小屏控制条更紧凑：倍速钮紧贴播放时长，窗口最小可缩到 360×180
- 平时窗口也能缩到小屏尺寸（480×270），不必进小屏
- 取流与起播更快更稳：切换到单集流端点（对齐官方 App），批量预取、起播倍速出生即位
- 冷启动白屏治理：窗口随前端就绪亮出，冷启动加载态品牌化
- Windows 下启动预热与封面转码不再闪黑色控制台窗

### 🐛 修复

- 0.4.4 部分设备视频播放失败：设备注册逻辑修正（#8）
- 切小屏再切回正常模式丢失顶部分类、滚轮换不了剧
- 切换分类 tab 即切换在播视频，不再「点了没反应」
- 音频建流偶发失败后的恢复更稳：冷却拉长避免反复撞墙
- 起播开头倍速短暂不对的一段

## [0.4.4] - 2026-10-12

### ⚡ 优化

- 自动连播不再每集黑一两秒：当前集起播后即在后台预取下一集的流
- 起播与切剧更快：预取改为首帧出画立即触发、按续播位置选集，预取可让位当前集
- 设置页缓存清理统一：在线流 / 兼容转码 / 封面三处缓存合并为统一占用统计与一键清理（封面缓存此前从无清理入口）

### 🐛 修复

- 全新安装的机器封面全部无法显示：HEIC 转码缓存目录缺失，下载转码成功却在写盘一步静默失败
- 「一键安装」HEVC 扩展在多数网络下必然失败：下载直链被文件床反盗链策略拦截，改用国内直连镜像
- 装了 HEVC 扩展的机器仍被误触发整集转码：解码类错误先静默重试一次自愈，复发才进兜底

## [0.4.3] - 2026-10-12

### ✨ 新增

- 无 HEVC 扩展的机器完整自救链路：解码能力探测、应用内引导安装扩展、选流自动翻转到 H.264、连播时预转下一集
- 播放器快捷键自定义（设置页点按捕获即改）与窗口最小化自动暂停
- 自动切季：当前季播完按季数挑选下一季，不再依赖服务端顺序
- 选集浮层「系列剧」各季卡片显示集数
- 上新日历切换日期改为懒翻页：秒出当天内容，滚到底再加载更多

### ⚡ 优化

- 界面控件全面对齐 shadcn 规范：登录弹窗、表情选择器、筛选面板、页内 tab/频道胶囊/日期条等统一为标准组件与胶囊形
- 互动/发送类操作的失败提示收敛统一，不再重复弹或静默失败
- 榜单热度、评分、收藏激活等语义色统一为全局色板，暗色主题观感一致
- 找剧/榜单/历史等列表键盘与滚动行为细节打磨

### 🐛 修复

- 页内 tab 胶囊圆角与文字颜色在深色主题下不可见的问题
- 上新日历切换日期卡顿（原先一次拉取当天全部数据）
- 相关推荐卡片跳详情时，未上线剧误入报错页
- 时间戳统一 UTC 毫秒；修复部分错误提示文案与契约语义
- 解码类播放错误现在会正确触发转码兜底

## [0.4.2] - 2026-10-11

### ✨ 新增

- 批量管理：历史/收藏/点赞/预约四页支持多选批量删除与批量取消（对齐官方 App）
- 收藏页新增真人剧/漫剧类型筛选；找剧新增「已完结/连载中」状态筛选
- 播放器快捷键可自定义（默认抖音网页版同款），设置页点按捕获即改
- 窗口最小化自动暂停、恢复后继续播放（设置页可关）
- 搜索结果与找剧卡片显示热度/标签

### ⚡ 优化

- 上新日历对齐官方 App：个性化内容集、翻页修重、滚到底显示「没有更多了」、渐进渲染
- 找剧/排行榜/新剧/历史等全部列表：返回后保留筛选、tab、搜索词与浏览位置
- 榜单/日历/预约行卡统一：未上线剧点击进详情（含预约），已上线行内直接播放
- 上新日历未上线剧展示预约入口，已上线显示播放

### 🐛 修复

- 上新日历翻页重复条目与分页失效（翻页参数对齐官方 App 抓包）
- 日历/预约页未上线剧点击误跳播放页导致报错
- 新剧推荐翻页缺会话参数导致内容重复
- 返回列表后 tab 跳回第一项的问题（预约/历史/收藏等）

## [0.4.1] - 2026-10-10

### ✨ 新增

- 封面/头像代理魔数嗅探透传：本就可以直接渲染的图片不再转码，出图更快

### 🐛 修复

- 头像地址统一规整：http 强制升 https、未知格式改走本地代理，大幅减少裂图
- 登录态资料每次启动与服务端核对一次，以服务端为准

## [0.4.0] - 2026-10-10

### ✨ 新增

- 剧评互动全链路：剧评/评论的回复列表、剧评点赞、删除自己的评论/剧评/回复
- 剧评评分：写剧评可以打分，详情页展示剧均评分
- 选集浮层新增「系列剧」分组，一键切换同系列其它季
- 剧集简介常驻全文，不再折叠截断

### ⚡ 优化

- 回复区展示对齐官方 App：分页去重、发送/展开即时反馈
- 收藏/点赞等互动态写回缓存，评论/剧评等社交数据每次实时拉取

### 🐛 修复

- 剧评互动页偶发整页崩溃（组件参数漏传）
- 控制栏弹出浮层被阴影遮挡、音量条同类遮挡问题
- 登录态自愈：登录/用户信息响应原文落库、数字 uid 自动修复，免重新登录

## [0.3.1] - 2026-10-09

### ✨ 新增

- 沉浸流自动接上观看进度：本地档案 → 云端历史 → 第 1 集，三档起点续播

### 🐛 修复

- 修复两个启动期崩溃（重复 import 与缺失参数）

## [0.3.0] - 2026-10-09

### ✨ 新增

- 榜单滚动翻页（对齐官方协议，无限下滑加载）
- 剧评功能上线：详情页「剧评」tab 可发表整剧剧评
- 榜单行尾动作按剧状态区分：未上线可预约，已上线直接播放
- 未上线剧集的详情降级视图（「即将上线」+ 一键预约）

### ⚡ 优化

- 找剧/榜单/新剧长列表渐进渲染，滑动更顺；历史页点击卡顿专项修复
- 磁盘清理列表更稳，设置页清理按钮有结果反馈

### 🐛 修复

- 预约状态切榜不丢；预约/取消不再被列表缓存吞掉
- 应用内检查更新改用免认证直链，修复部分网络环境检查失败

## [0.2.0] - 2026-10-09

### ✨ 新增

- 默认观感改为黑色主题，侧栏默认折叠
- 播放到剧终自动接力下一季或推荐内容

### ⚡ 优化

- 悬浮控制层收起时鼠标指针同步隐藏
- 进度条细化：静止时 2px 不挡画面，悬停加粗提亮
- 小窗进度条与主窗口同一交互

### 🐛 修复

- 「看到第 N 集」比实际进度大 1 的显示问题
- 预约/取消预约被列表缓存吞掉，操作看起来无效
- 封面转码能力补齐（系统解码 → ffmpeg → 纯软件解码），更多封面可正常显示
- 全新安装首次启动闪退；升级改名后桌面快捷方式不更新
- 小窗切回大屏后播放按钮状态不同步

## [0.1.0] - 2026-10-09

### ✨ 新增

- 首个公开版本：推荐（沉浸刷剧）/ 找剧 / 榜单 / 新剧 / 历史 / 收藏 / 点赞 / 预约 / 下载 / 设置全页面
- 抖音系互动栏、B 站式控制栏显隐、观看进度 5 秒首次上报（对齐官方客户端）
- 历史三态筛选（全部 / 未看完 / 已看完）与历史、收藏、点赞、预约四页标题搜索
- 设备档案生命周期管理（探针轮换 + 备份 + 退避重试）

## [0.0.1] - 2026-10-09

构建链路与发版验证版本。
