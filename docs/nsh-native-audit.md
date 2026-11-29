# NSH 补丁与 crate 边界审查 / NSH and crate boundary audit

基线：番果 `v0.9.2`（`62656fd1`），NSH 官方 `v0.7.2`（`0c29b5e`）。按 Git blob 对比：当前快照保留的 2,402 个文件中，2,351 个与官方相同、39 个同路径有差异、12 个为本地新增。上游未纳入快照的文件不计作补丁；原始差异数也包含文档、工作区配置及测试，不等于运行时补丁数。以下按 13 个独立行为组盘点。

| 行为组 | 本轮结论 | 移除条件或原因 |
| --- | --- | --- |
| macOS 搜索输入对齐 | 撤掉底层实现 | 固定原生文本对齐，居中提示用不接收指针和辅助技术的 NSH 文本；避免编辑期间变更原生输入对齐。 |
| 桌面空白点击释放焦点 | 保留 | Windows 原生已覆盖普通文本输入，但本地行为也覆盖键盘聚焦的其他控件；macOS 默认语义不同。应用层的搜索浮层已经自行管理点击，不能证明其余控件可以一起撤。 |
| Windows 播放帧调度与真实呈现反馈 | 保留 | 普通 `request_animation_frame` 不是拥有窗口的合成器帧请求，也不代表本帧成功提交。需要等价的拥有窗口调度、呈现回执及 GPU 资源租约。 |
| Windows 实际窗口 HWND 和显示器更新 | 保留剩余部分 | 隐藏宿主下的应用窗口可见性已经由 0.7.2 接管，`system.rs` 与官方一致；供视频/窗口观察用的真实 HWND 和显示器色彩更新仍有本地实现。 |
| Windows 同画布 scRGB | 保留 | 本地语义包含 SDR 白点、线性 FP16 的视频及图片混合。原生 SDR 视频/独立表面不等价。 |
| Windows 交互会话屏幕状态 | 保留 | 用交互会话而非控制台的显示状态，覆盖远程桌面和 Hyper-V；需上游支持或双会话真机验证。 |
| Android 旧版 IME、安全区和标签栏 | 保留 | 适用于 API 26–29 的旧版窗口边距；需在系统键盘展开、收起及全屏时复验。 |
| Android HDR 独立表面准入 | 保留 | 需要识别遮罩、圆角祖先裁剪、透明度与相交覆盖层，不能只凭原生 Surface 可用就切换。 |
| Android SDK 平台查找 | 条件候选 | 原生已认 `android-37` 与 `android-37.0`，本机也是后者；本地仍覆盖按 `source.properties` 识别的非标准稳定目录。两个构建入口统一为标准 SDK 布局并验证 APK 打包后才撤。 |
| `nativeHost` 构建／暂存和移动重链接 | 保留 | 原生默认宿主不消费番果自制 Android 活动、资源、清单及编解码重链接材料，也没有等价的暂存钩子。 |
| macOS 注入 dylib 签名 | 保留 | 原生校验嵌套代码，但没有为该暂存钩子注入的 dylib 签名；未来应支持统一的签名身份传递并先签内层。 |
| Windows 安装器简体中文 | 保留 | 0.7.2 的原生 Inno 脚本没有等价的 `installerLanguage`；不能通过换成 MSIX 规避。 |
| Windows 显示名、快捷方式和升级兼容 | 保留 | 需保留内部 `guava`、现有安装目录和 AppId；产品显示名、快捷方式图标与旧名称清理是不同契约。 |

结论：**当前撤 1 组；1 组随 SDK 目录约定可再撤；其余 11 组的剩余部分未找到等价实现。** 已经在 v0.9.2 从框架撤掉的 Windows 搜索点击补丁不重复计数。上游主线的 [#3575](https://github.com/longbridge/nsh/pull/3575) 是 Apple/Android `Input.onPress`，不是输入对齐修复；等稳定版后可复查应用层的候选重开处理。

## crate 与功能模块边界

基线的 `cargo metadata --locked --no-deps` 有 30 个工作区 crate、91 条内部依赖声明（含按目标声明），NSH 不直连 API、service 不反向依赖 NSH。自有 711 个 Rust 源文件中，107 个超过 300 行、24 个超过 500 行。优先解决依赖方向和状态所有权，不以 crate 数量或机械拆行数为指标。

- 本轮收回两个 NSH 生产依赖：`store` 退为测试依赖；`bytevc2` 只经播放链使用。通用容器查询走 `video`，编码识别走 `media-types`。数据库装配、档案、历史和合并任务的持久化调用都由服务层拥有。
- 保留真实平台边界：AppKit/UIKit 宿主、媒体适配和 Windows NativeComponent 的语义及依赖不同；共用 Apple 实现已独立，不为了减少 crate 数量再合回去。
- 播放器按活跃媒体源、下一集交接、快捷键与生命周期收口。预备与自动交接共享一套开关条件；当前剧集匹配、缓存租约、异步任务 owner 和副作用注册顺序保留。
- 个人片库将批量选择、删除确认回执、部分失败提示和分页重置集中到 `selection`；页面只装配输入和列表。用 5,000 项夹具验证部分成功时只删成功项，失败项留在选择中。
- 文件仍按职责拆分而不是按行数拆；签名文件不因行长做协议敏感的重排。

## 回归验证

- macOS 原生窗口：搜索候选点击、清空后重输及重开候选通过。在线播放实测第 1 集拖到 98/106 秒，随后进入第 2 集并开始播放；同一访客设备配置下，v0.9.2 和重构分支均通过。一轮重构分支测试曾等待下一集超时，不能据此判定在线取流已无波动。
- 本地连播：最初的 H.264 夹具不在现行本地解码白名单，会回退在线，不计为本地覆盖。换成两个 Apple 原生编码的 HEVC 样片后，Mac 实测第 1 集自然播完，自动进入第 2 集且计时推进；分别显示夹具特有的 15 秒、18 秒总长，不是在线源的 106 秒、105 秒。未出现 `0P`。
- Android ARM64 API 37 模拟器：使用 NSH 0.7.2 官方 embedding SDK 和 `android-37.0` 完成 APK 打包、签名校验和安装。首个构建发现 Android 原生提示和 AppKit 提示叠加；修正后保留 Android 原生提示，触屏点搜索候选进入正确详情，起播、拖到第 1 集尾段、自动切第 2 集均通过。这是模拟器结果，不覆盖真机或 API 28–29。
- `hongguo-nsh`、`hongguo-service`、`hongguo-video` 的 44 项库测试通过；全工作区 Clippy 和 `git diff --check` 通过。Windows 尚未真机回归，相关平台补丁未撤。

English: Of 13 behavior groups, one Mac input-alignment patch is replaced in the application, one Android SDK lookup patch is conditional on standardizing SDK layouts, and the remaining platform/packaging extensions are not equivalent to native NSH 0.7.2. The NSH runtime no longer depends directly on the store or the ByteVC2 decoder. Active media source handling, next-episode handoff, key bindings and library batch operations have dedicated owners. A 5,000-item fixture verifies that a partial deletion keeps failed selections and unaffected rows.
