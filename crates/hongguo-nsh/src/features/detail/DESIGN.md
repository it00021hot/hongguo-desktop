# 详情、来源档案与未上线状态

生产与离线预览共用 `presentation::render`；来源页通过 `DetailPrefill` 保留实际剧集 id、标题、封面、标签、简介与来源页显式上线态 `is_online`。普通 `Detail(id)` 保持原入口；两种详情按 id 复用导航栈位置，后退仍回来源页。导航的父分区与侧栏选中分开：详情/创作者不选中任何侧栏项，Player 选推荐。我的→预约（待上线）行点击以该条 `CalendarItem` 构造 `DetailPrefill::from_calendar` 走 `nav.detail`（等同上新日历/待上线列表），预约（已上线）行沿用 `Detail(id)`。

分集仍先调用现有 resolver，只有真实成功结果进入 registry/store。来源快照只在没有成功档案且解析失败后派生为零集视图，不写数据库、不伪造可播放的集号。上线态采用二态 `SeriesMeta.is_online`（`false` = 未上线/无法确认，没有未知态；`online_time` 不再作上线判据）：`DetailPrefill` 携带来源页显式态 `is_online`（日历/预约取 `CalendarItem.is_online`，榜单与搜索结果取 `!RankItem.upcoming`，相关作品取 `episode_cnt > 0`，联想与创作者作品无已确认显式态默认 false）；元信息请求成功时以解析结果为准，失败时由来源 prefill 兜底构造 `SeriesMeta`（`DetailPrefill::metadata()` 带出 `is_online`），元信息未返回前暂按来源显式态；无 prefill 且元信息尚未返回时保持解析中，不提前显示错误或未上线，元信息返回后再判定。来源快照（未上线）或 `!meta.is_online` 的元信息解析失败时派生同一零集视图并启用预约/取消预约；确认已上线（`is_online=true`）或元信息未成功又无来源快照的解析失败保留错误和重试。已有真实分集在刷新失败时仍优先，不能被快照替换。元信息独立失败时有来源才降级为来源头部；登录身份改变重新请求元信息，让实际演职员资料跟随账号。

未上线动作使用原页面“即将上线”和预约/取消预约，隐藏播放及不适用的收藏/点赞/追更。预约成员从现有线上/待上线两个全集 API 获取，写入仍调用原 `reserve_series`，匿名请求打开统一账号入口。写入单飞；错误保留之前成员状态，旧账号异步结果不能修改当前账号。成功通知统一 library revision，无独立事件泵、轮询或 UI 磁盘操作。预览仅更改本地状态。

预约整季对齐官方 7.4.9.32：点击预约先发当季单季预约（`item_type=1, op_type=1`）；响应无 `subscribe_series_album_detail`、`related_album_id` 为空/全空白，或 Core 的 `needs_whole_series_confirmation` 为 false（如 ID 非正整数等不可用值）时保持原「预约成功」提示且不弹确认。Core `needs_whole_series_confirmation` 为 true 且 `related_album_id` 非空时先将当季标记为已预约，再弹出共享 `ui::confirmation` 确认框：标题「本季预约成功，为你预约该系列全部季？」、取消 `common.cancel` 与确认 `common.confirm`，正文 `detail.seriesReserveHint`（确认后预约该系列全部季，取消仅保留当季预约）；不按客户端季数推算，是否可整季由 Core 返回字段决定。确认后单飞调用整季接口（`item_id=<related_album_id>, item_type=18, op_type=1, wish_list_all_del=0`）：成功提示「已预约该系列全部季」并通知 library revision；失败保留当季已预约状态并提示错误原文；取消或 Escape 关闭确认框，当季预约保持。再次点击已预约按钮即取消，只发当季 `item_type=1, op_type=2`：响应带 detail 提示「系列预约已取消」，否则沿用「已取消预约」。身份变化重置状态并关闭确认框，旧账号异步结果不落地。确认框沿用共享 Alert 语义、Escape 关闭、减少动态效果与语义令牌。详情页经 `detail/reservation_gateway.rs` 调用 `reservation_service::set_reserved` 取回 detail 与确认标记，并以 `reserve_whole_series` 发起整季请求；整季 ID 校验与同 ID 单飞由 service 承担。

布局逐项取自 `SeriesDetailPage`：正文 max1152，桌面水平32/垂直24；小于768水平16/垂直16、底留144。海报按窗口断点176/112，间距32/12；标题24/33与18/24.75（实际leading-snug=1.375），不能以桌面设备类型代替窄窗判定。窄窗顶部保留全宽开播，底部仅收藏/点赞，原生桌面按钮40高/左右16/上下10，栏位在50高 BottomNav 上方留6。实际手机按钮保留48触摸尺寸。正文滚动不移动动作栏，未上线不显示此栏。

演职员详见 Creator DESIGN；剧情仅非空时显示，14px/22.75px（leading-relaxed=1.625），超过48字才给展开，展开后不制造原页面没有的折叠按钮。零集选集显示原空态文案，其Empty桌面md:p12优先于基础py10，故48px而非40px。徽章沿实际基线，含透明1px边，零集仍为“全0集”而不是自造新徽章文案。日历来源沿原CalendarRow传recTags，相关推荐传tag/videoDesc，不能拿category替换真实传参。

动效沿已有 Navigation、Button 和 focus ring，不增加位移/缩放。动作栏采用公开背景透明与8px backdrop blur；减少动态效果时无额外动画。失败、预约中、已预约、空分集均有本地化文字，颜色只用语义令牌。

回归先复现带来源仍显示空标题/错误重试/开播的旧行为，再验证来源头部、零集动作及预约切换。窄窗旧版本缺动作栏的红证据单独保留。原 Tauri 完整生产组件使用同 creator JSON、固定解析失败缓存，0外部请求；NSH 用同 LayoutPreview 验明暗/480宽。离线预览不代替真实官方预约、账号或手机验收；浏览器与原生文字平滑差异保留真实400字重。

当前定向检查：详情8项与导航2项通过；日历标签旧映射实际红后修正绿；找剧12项包含身份翻页边界。Creator已有6项及原生明暗2项；Upcoming预约/取消与480窄栏收藏/点赞原生明暗4项通过。原生截图显式ImageSrc::svg_markup并用公开fill_current/stroke_current切选中图标，无SDK改动。Tauri参考等待可见本地图片decode和两帧绘制再截图，避免懒加载灰底误作基线。
