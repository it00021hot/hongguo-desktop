# 红果官方 App API 端点清单
> 官方 APK（com.phoenix.read）静态提取的全量路径清单（1302 条，含本项目
> 未接的接口域）见 [`hongguo-apk-endpoints.md`](hongguo-apk-endpoints.md)——那份只是
> 路径在场，参数/签名/响应口径仍以本文件抓包为准。

## 0. 公共约定与设备身份
**版本身份**（全仓唯一出处 `hongguo-signer::device` 常量）：

- 业务请求：`version_code/update_version_code/manifest_version_code` 取
  `APP_VERSION_CODE_STR`、`version_name` 取 `APP_VERSION_NAME`
  （常量唯一出处 `crates/hongguo-signer/src/device.rs`）、`pv_player` 与
  version_code 同值。
- UA（`video_ua()` 产出）：
  `com.phoenix.read/{APP_VERSION_CODE_STR} (Linux; U; Android 14; zh_CN; Xiaomi 14; Build/UKQ1.230804.001;tt-ok/3.12.13.20)`。
  UA 尾段是匿名风控闸门：匿名请求必须用 `tt-ok/…` 尾段，
  `Cronet/TTNetVersion:…` 旧尾段会被静默拒。
- 公共头：`passport-sdk-version: 5051452`、`x-vc-bdturing-sdk-version: 4.0.3.cn`、
  `sdk-version: 2`、`x-ss-req-ticket: {ms}`。`x-tt-request-tag` 与 `x-tt-dt`
  业务请求**不带**，匿名带上会被静默拒。

**设备身份两态**：

| | 匿名档案 | 注册档案 |
| --- | --- | --- |
| 档案字段 | cdid + 机型指纹（无 iid/device_id/openudid） | cdid/openudid/device_id/iid + ttreq 票 |
| cookie | 必须零 cookie（自报未知 install_id 反而被拒） | `install_id={iid}; ttreq={票}`（同源，注册响应 Set-Cookie 下发） |
| 能力 | 信息流/搜索/详情可读，**不可取流**（顶栏 tab 面不同，feed 无短剧 tab） | 全量可用（含取流，见「取流端点」节） |

**设备注册 `POST log5-applog.fqnovel.com/service/2/device_register/`**（实现
`hongguo-api::register`；TNC 把字面量 `log.snssdk.com` 派发到
`log5-applog.fqnovel.com`。版本身份钉 `REGISTER_VERSION_*`，代际标记
`REGISTER_REGIME = "75132:4.3.2-rc.44.2-bugfix"`。**applog 裸形态：无签名五件套**——
官方由 bdinstall SDK 发出、本不带业务签名）：

- 入参 query（2026-11-10 官方 7.4.3.32 实抓）：依次为 `req_id`、
  `tt_data=a`、`cronet_version=8d40f833_2026-03-03`、
  `ttnet_version=4.2.243.31-douyin`、`use_store_region_cookie=1`。
  同一次注册重试沿用 URL 和加密 body 内的 `req_id`。
- 入参头：`User-Agent: {register_ua()}` +
  `content-type: application/octet-stream;tt-data=a` +
  `log-encode-type: gzip` + `x-ss-req-ticket: {ms}` +
  `x-vc-bdturing-sdk-version: 4.0.3.cn` +
  `x-neptune: -8|50:51:59:30:40:47:49:39` + `x-ss-stub: {body MD5 大写}`；
  零 cookie；8 秒超时。bdinstall 本体只强制 `Content-Type`，其余由 TTNet
  拦截层补。
- 入参 body：TT-Encrypt V5 包注册口径指纹 JSON。加密格式（实现
  `tt_encrypt_v5_full`，逐字节锁 `tt_v5_reproduces_accepted_body`）：
  - `packet = magic("tc\x05\x10\x00\x00") ‖ salt(32 随机) ‖ AES-128-CBC(PKCS7(payload))`
  - `derive(salt) = sha512(sha512(salt) ‖ ORD_LIST(64))`；`key =
    derive[0..16]`、`iv = derive[16..32]`（**包内无 IV 字段，iv 不上线**）
  - `payload = sha512(gz) 完整 64 字节 ‖ gz`；gzip 头 XFL/OS 覆写 `00/00`
- 注册 JSON 关键字段（全表见 `register_json_str`；版本身份与构建字段已按 7.5.1.32 APK 校正）：
  版本身份 `75132/7.5.1.32`；bdinstall `j90.j`：`sdk_version: "4.3.2-rc.44.2-bugfix"`、
  `sdk_version_code: 403024451`、`sdk_target_version: 30`、`git_hash: "30e8a4b"`、
  `sdk_flavor: "cnInner"`、`not_request_sender: 1`；`assets/ss.properties`：
  `release_build: "efc910a_20261223"`；`sig_hash` =
  `md5(cert_der) = 56a962410c494bbaf0b58dba20cae56f`、`display_name:
  "红果免费短剧"`；无 `scene` 键。机型耦合字段取自指纹池
  （`fingerprint_for_cdid`）。身份字段：`cdid`/`clientudid`/`req_id` 各自
  UUIDv4；`openudid` 16 位随机 hex；`apk_first_install_time` 按 cdid
  确定性回拨 1~30 天。
- 出参：`{"server_time","device_id","install_id","new_user","device_id_str",
  "install_id_str","device_token","klink_egdi"}` + Set-Cookie `install_id` / `ttreq`。
  官方 7.4.9.32 的回执解析读取 `device_id_str` 和 `install_id_str`。番果用这两个字段激活档案，要求它们为非零十进制 ID。
  `klink_egdi` 随当前档案存储，由同一身份的业务请求使用。
  `device_id: 0` = 被静默拒（格式或指纹有变）。

**官方设备身份的确定性**：cdid/openudid 由 ANDROID_ID 等设备种子派生
（pm clear 后不变）；服务端对同一指纹恒回同一 install_id——「清数据
不掉身份」的根因。

## 来源与总述
来源：官方 Android App（com.phoenix.read）mitmproxy 抓包实测。业务端点
在 `api5-normal-lq.fqnovel.com`（下称 **lq 域**），签名五件套
（x-gorgon/x-argus/x-ladon/x-helios/x-medusa）+ `x-reading-request: {ticket_ms}-{random}` 头。
响应普遍为 **brotli 压缩 JSON**（请求头带 `accept-encoding: gzip, deflate, br`）。
业务参数一律放 **URL query**（POST 也是），POST body 另有 JSON 业务体。

公共 query 参数（每个请求都带，签名覆盖）：`device_platform=android, aid,
version_code, manifest_version_code, app_name, channel, device_type,
device_id/iid/openudid/cdid, os=android, os_version, dpi=460, resolution,
host_abi=arm64-v8a, _rticket={ms}, …`（即设备档案全量字段 + 时间戳，
见 `hongguo-signer::device::DeviceProfile`）。

**请求形态两族**（对齐时别混）：

|           | lq 域 reading 系                                    | sinfonlineb 域（landpage）                 |
| --------- | --------------------------------------------------- | ------------------------------------------ |
| 端点      | 榜单/新剧/日历/预约列表/搜索/弹幕/预约操作          | landpage（取流见下节，不走这一列）         |
| 头        | x-ss-dp + lc + x-reading-request（无五件套）        | 全签名五件套                               |
| POST body | **一律 gzip**（`Content-Encoding: gzip`）           | 未压缩（服务端两种都收）                   |

**参数必须逐值对齐抓包，不能凭「也能用」保留旧值**：`send_code` 的
`type=1` 能发码但被服务端按「换绑」场景处理（目标号已绑定其它账号时
报 1001），短信登录发码场景是 `type=3731`。

**桌面取流端点**统一使用当前设备的 MetaSec v5 会话和 Cronet 六头。固定许可与原生材料由仓库版本资源提供，构建时本地校验并随应用携带；构建与播放均不下载 APK，设备会话仍独立交换与持久化。

```
POST https://api5-normal-sinfonlinea.fqnovel.com/novel/player/video_model/v1/
POST https://api5-normal-sinfonlinea.fqnovel.com/novel/player/multi_video_model/preload/v1
POST https://api5-normal-sinfonlinea.fqnovel.com/novel/player/multi_video_model/player/v1
POST https://api5-normal-sinfonlinea.fqnovel.com/novel/player/multi_video_model/v1/
```

- 官方 7.4.9.32 静态分析显示，首页候选预取用 `OUT_FEED`（`preload`）。开启首页下一集预取配置时，该路径也能在临近片尾时预取同剧下一集。独立播放器的 `INNER_FEED` 候选用 `player`。主动点播可按配置等待进行中的预取，需要发请求时可走单集接口。
- 番果主动点播先复用缓存。`recent_read_video_opt_v653` 启用等待时，在允许的入口按 `wait_model_time` 等待同一 VID 的在途预取，超时或仍缺模型时发单集取流。批量接口用于后台预取，场景由首页或独立播放器决定。首页同剧下一集由 `video_feed_preload_next_episode_v699` 控制，进入配置的片尾窗口才预取紧接的一集模型。自动切集和预加载媒体层仍按界面状态决定。
- 签名头为 `x-khronos`、`x-ladon`、`x-argus`、`x-gorgon`、`x-helios`、`x-medusa`。签名使用最终 URL 和 gzip 后的 body。带 `x-ss-stub`、`x-ss-dp`、`lc`、`x-tt-store-region`、`x-tt-store-region-src`、`Content-Encoding: gzip` 与档案 cookie。实抓 query 将 `_rticket` 放在第 4 项。
- **新匿名会话的播放 flags**：`x-medusa` 字段 10 与 `x-gorgon` 第 4–5 字节必须为全零；字段 21 为 `369`。旧 `0x0504` flags 只兼容部分历史会话，对新注册设备会得到 HTTP 200 / 0 字节。SDI 会话交换使用独立的 `SDI_FLAGS=2`，不能与播放 flags 混用。2026-12-16 用全新注册的 7.4.9.32 设备验证：修正 flags 后批量预取返回 25–27 KB 真实模型，并完成 720P 渐进流填充与首帧呈现。
- `video_player_api_dr_scene` 选择带场景路由或无场景路由。`multi_video_model_opt_v668` 独立控制 ID 格式。两项均优先读取 AB，再读取普通设置，默认关闭。分组开启时批量按条目类型写入 `mixed_video_id_map`。分组关闭时仅无场景路由带逗号分隔的 `video_id`，有场景路由省略 ID 字段。批量 `video_platform=1024`。
- 分集档案使用同一个场景开关。开启时路径段与 `dr_scene` 同值：预取与详情页走 `/novel/player/multi_video_detail/preload/v1` 发 `dr_scene=preload`，播放器内补拉走 `/novel/player/multi_video_detail/player/v1` 发 `dr_scene=player`（官方 `TrailerDataCenter` 实值）；关闭时走 `/novel/player/multi_video_detail/v1/` 并省略该字段。`digg_interface_opt_703` 控制批量详情的 `disable_digg_stat`，`short_video_relate_book_migrate_to_expand_data_v717` 控制批量详情及详情页元信息的 `disable_video_relate_book`。两个布尔字段默认 `false`。
- 搜索结果打开时，单剧详情请求发送 `source=4`、`caller_scene=search` 和 `detail_page_version=0`，并从同一响应读取页头及当前剧的有效分集。单剧详情失败或缺少有效分集时，分集档案才以 `source=7` 和 `caller_scene=search` 补拉。可取得窗口尺寸时，两条请求使用窗口的实际像素宽度，并随 `screen_width_px` 一起发送缩略规格。详情标记 `disable_play=true` 的分集不参与在线取流或模型预取。
- 单集始终带 `video_id`、`biz_param`。分组开启时带顶层 `content_type`，关闭时普通分集用 `biz_param.video_id_type=0`。独立播放器用选中分集档案里的 `content_type` 和 `video_platform`，缺省分别为 `1` 和 `3`。首页主动请求的 `source=9`，普通独立播放器 `source=4`。显式重拉启用 `use_os_player`。同一 VID 的主动请求有序执行。
- 清晰度和 MP4 对齐开关读取 `series_resolution_v635`，默认分别为 `true` 和 `false`。模型有效期读取同一响应节点的 `expire_time`。番果优先用同源 HTTPS 响应的 `Date` 和本机单调时钟计算远端经过时间，缺少有效 `Date` 时使用本机时间。缺少有效截止时间时沿用 600 秒缓存。
- `video_ip_direct_v699` 启用冷启动阶段且处于 `cold_stage_time` 窗口时，单集和批量请求发送 `use_server_dns=true` 及 `use_server_dns_scene=cold_start_stage`。窗口单位为毫秒，`0` 表示无限定窗口。
- `data.{vid}.video_model` 是 JSON 字符串。批量只缓存响应中按请求 VID 精确返回的条目，单集也支持 `data.video_model`。模型缓存重置会丢弃此前已发出的请求结果。流表支持数组和旧的 `video_1` 至 `video_8` 对象。单集 HTTP 200 空体时，普通播放可复用同一缓存代次内已经到达且仍有效的同 VID 预取模型。缓存未命中或强制刷新时归 `EmptyResponse`。非空响应里无可用流及 base 族非零错误归 `StreamMiss`。reading 系小写 `code` 走 `check_code`。
- 原档案验证、配置方式与历史端点证据见 [REQ-HG-003 播放对齐交接](./req-hg-003-playback-parity.md)。

### 预取动态配置

- `GET https://abtest3-misc-lq.zijieapi.com/common` 带 `cj_pay_sdk_version=8.1.7`、`ecomterm_sdk_version=44900`、`account_region=cn-gd`。`code=0` 时读取 `data.<配置名>.val`，包括 `peak_time_v629` 和 `peak_time_video_preload_opt_v605`。
- `POST https://is-lq.snssdk.com/service/settings/v3/` 使用 `Content-Type: application/json` 和单字节请求体 `0x00`。实抓业务参数含 `app=1`、`settings_time`、`font_scale=100`、WiFi 的 `network_type=4`、`account_region=cn-gd`。响应的 `data.settings_time` 供下次增量刷新，`data.settings.video_preload_prepare_v619` 提供候选数、字节预算和压制档。压制档每项采用 `集数x字节数`。
- 官方先读 AB 实验，再读普通设置，最后用内置默认值。原档案的实读结果见 [播放对齐交接](./req-hg-003-playback-parity.md#首页预取与媒体磁盘缓存)。

## 1. 排行榜（内容 tab × 子榜 × 筛选面板 × 月榜）
```
GET /reading/bookapi/bookmall/cell/change/v        # 注意 /v 不带斜杠
```

固定参数：`cell_id=7470092475068071998, tab_type=26, selected_items=all,
category_id=0, cell_sub_id=0, client_req_type=2, client_template=2, gender=2,
limit=0, offset=0`（其余定位参数见下）

**翻页协议**：

- 每页 **10 条**，响应 `next_offset` 步进 10（首屏响应可交付
  11 条——`next_offset` 仍是 10）
- **首屏**（换 tab/子榜/筛选/月榜后的第一批）：`offset=0`、
  **`unlimited_selector_change_type=2`**、不带 `session_id`、不带
  `filter_ids`
- **翻页续载**：`offset=next_offset`、**`usct=1`**、回传响应下发的
  `session_id` + `filter_ids`（本会话已下发的 series_id 逗号表，官方带
  尾逗号）+ `rank_version`（见下）。**续载带 usct=2 会被服务端当「换一批」
  处理——滚动加载重复/错乱的根因**
- ⚠️ **`filter_ids` 是全局排异**：带满 fid 的旧
  窗口重放，服务端不是重发原窗口，而是**跳过全部已见、从未见段接着发**
  （滚 3 页后重放 offset=10 → 回第 32~41 位）。因此该协议只能顺序增量，
  **任何带旧游标的全页重放都会跳档**（前端 staleTime=0 重挂载重拉正是
  这个形态）。项目的对策：`rank_list` 后端持有
  会话累积账本，对外**窗口语义**——同 (session, offset) 重放恒得同批
  条目（幂等），账本不够深才向上游顺序补页；`recommend_info.rank` 是
  页内位次（可重复缺号），连续名次由客户端按拼接序号自算
- `rank_version`：响应随行下发（data 与 cell_view 两层同值，JSON 数字），
  客户端全局记最新值、后续请求原样回传（字符串形态）

**月榜（榜单历史）**：月榜型子榜（必看/收藏/
臻果…）的选项表在响应 `cell_selector.outer_row.items[].sub_cell_selector.
outer_row.items[].background_selector.inner_rows[]`，与 panel_selector
同构：综合行 `date_all`（总榜）+ 年份行 `date_YYYYMM`（2026年 10月…
2025年 …）。选中值经 **`background_selected_items=date_YYYYMM`** 回传
（2026年9月 = `date_202609`），与 `panel_selected_items` 相互独立、可
同时携带；默认（当前月）可不传。

### 1.0 首页推荐流
信息流首页的**两段式**数据源（本仓 `fetch_recommend_feed` 同构）：

**首页（切 tab）**：`GET /reading/bookapi/bookmall/tab/v?client_req_type=4&tab_type=<T>`
（query 另带 bottom_tab_type=7/tab_index=0/screen_width_px=1078/stream_count 等 18 项
业务参数——与官方 cr=4 样本逐字段一致，其余设备参数由设备档案注入）

- ⚠️ **官方手机 App 的形态分场景**：
  启动首拉顶栏 `tab_type=16&client_req_type=1028`（响应只有 4 条 tab_item，
  **不带 feed**，首屏列表走本地缓存）；`tab_type=-1&client_req_type=3` 是
  按 bottom_tab 域取全部 tab 的通用查询；**切频道才发 `cr=4&tab_type=<T>`**
  （响应 tab_item 自带该频道 feed，本仓两段式即此形态）；信息流刷新走
  `cell/change?client_req_type=2`。注意点频道 tab 会自动续播上次看的剧
  （直接进沉浸页），抓不到 cr=4 不代表它没发
- tab 表：**关注 45 / 漫剧 36 / 真人剧 39 / 推荐 16**，`tab_item[T]` 自带
  `bookstore_id`（=cell/change 的 plan_id，**每 tab 不同**）+ 会话 `session_id`
- **7.5.1.32 顶栏实测**：客户端身份 `75132/7.5.1.32`（`REGISTER_REGIME=75132:4.3.2-rc.44.2-bugfix`）下，
  `fetch_feed_tabs` 的 `tab_item[]` 返回 **45:关注 | 105:年度大赏 | 36:漫剧 | 39:真人剧 | 16:推荐**；
  壳只按返回顺序与标题渲染，不为任何 tab 合成/补位。`105`（年度大赏）按产品决定从顶栏过滤不显示，不提供入口和页面，不向 Feed 接口请求 `channel=105`；未知 tab_type 不伪造请求。`45` 关注是否下发
  由服务端/身份决定（实测某次游客启动 API 只返回 `105/36/39/16` 四项），壳不得自行补回。
- **关注 45**：登录后用 `show_type=648 (HgFollowContentCell)` 定位作品流，不能拿
  `647 (HgRecommendPeopleCard)` 翻页。作品直接是子 cell 的 `video_detail`，而不是
  `video_data[]`。作品身份和起播取 `video_detail.video_list[0].series_id / vid`；
  `related_album_id` 是底栏关联剧，不应当作作品播放目标。续页同样按关注 cell 解码。
  PUGC 卡片按作品单独播放，展示 `ugc_user_info` 的创作者和 `bottom_bar.text`；
  「观看关联短剧」进入关联剧播放器，走关联剧自己的档案和续播记录，不复用高光的 vid 或集号。
  当 `bottom_bar.bottom_bar_type=album` 时，该 ID 指向创作者合集而非短剧。
  合集播放器用 JSON `POST /novel/player/album_detail/v1/`（`album_id`、
  `need_video_detail_info=true`、`biz_param.source=4`）；作品顺序取
  `data.album_data.video_detail_list`，用 `data.video_detail_data` 补充缺失详情。
  从作品打开合集时先对视频 VID，再对合集成员 ID，最后用唯一匹配的服务端集号定位；
  找不到对应集时提示重试，不默认播开头。作品字幕保留真实集数，不加「高光」角标。
- **选择服务端推荐 cell**：优先 `show_type=407`（cell_name=「猜你喜欢」），
  而不是第一个运营卡（例如 `show_type=583`）。旧版响应缺少类型时，才从嵌套
  `cell_data[].video_data[]` 找有影片条目的 cell；不把任意运营卡作为空批的续页定位。
- **推荐流和顶栏的分页独立**：外层 tab 的 `has_more=false` 不是短剧推荐流的结束标记。
  使用有效的推荐 cell、计划和会话启动续页；优先使用推荐 cell 的会话、偏移和显式
  `has_more`，随后以 `cell/change` 的返回为准。续页未返回新会话时沿用本次会话。
- NSH 只按服务端返回的剧集顺序展示，不在流尾拼接观看历史或收藏。历史仍用于命中同一剧时续播。
- 用推荐的 id 打 tab39 服务端回落混合池（全 1004 漫剧）——「真人 tab 全是
  漫剧」的根因；取错 cell 则翻页恒空——「漫剧 tab 空批」的根因

**翻页**：`GET /reading/bookapi/bookmall/cell/change/v`（cell_id + plan_id 用
目标 tab 自己的）+ 三件套：`session_id`（首页下发）+ `offset`（**上一页响应
的 next_offset**，例如 0→6→12）+ `filter_ids`（已下发过的 series_id 逗号表）。
个别响应仍会重复，NSH 合并时保留已加载的顺序并按 ID 去重。

- 响应 `data`：`cell_view.cell_data[].video_data[]`（条目身份在
  `video_detail`：series_title/series_cover(_uri)/series_id_str/episode_cnt/
  series_play_cnt/content_type/category_schema）+ has_more/next_offset/session_id
- **展示字段**：
  - 热度行（火焰图标+文案）= 条目级 `rec_tags[]` 的 `data_type=1` content
    （「共217万人在追」「真人剧新番榜 No.4」「4920万热度」，多段拼接）
  - 运营角标 pill = `video_detail.tag_info.text`（「新剧」，官方随 bg_color）
  - `secondary_infos`：data_type 缺省/0=季徽（「第1季」）、3=题材、4=评分
    （「9.6分」）
- 内容按时间桶在服务端轮换，「换一批」= 新会话重拉（filter_ids 清空）
- 我们的落点：`recommend/mod.rs`（`fetch_recommend_feed`）（两段式 +
  配置进程缓存 + 抓包已知值兜底）+ `discover_cmd` + `useFeed` 三件套翻页
- ⚠️ **翻页必须带 `filter_ids`**：翻页请求 `offset=0` + session +
  filter_ids=已刷过的 series_id，服务端不做会话内去重，漏传会重复刷
  已看过的剧
- **取流选路**见「取流端点」节。模型暂存有效期为 10 分钟，首页候选固定使用 `preload/v1`。
  `mixed_video_id_map` 按**条目 content_type 原样串**分组（key 错配 →
  不发货；漫剧 feed ct=1004→"1004"、真人剧 ct=1→"1"、书城 cell 条目
  1001→"1001"）。未注册 content_type 不猜 key。
- 档案预取（非流表）：`multi_video_detail/preload` 的 `series_id` 是
  **逗号串**（6 部一发），响应 `data[series_id]` 按剧分发。
- `content_type` = **这一集所属剧的真实类型，随剧变**（官方样本
  1004/1/1001 各配其剧，不是协议常量）。
- 单集链路（`fetch_play_url`）先检查模型暂存，再请求 `video_model/v1/`。vid→content_type 注册来源：
  推荐流解析（入口 vid）、分集档案解析（整剧各集，`video_data.content_type`）、
  批量分组、壳起播（整剧注册）。未注册报 `ContentTypeUnknown`，不填占位。
- ⚠️ **不要用 landpage（找页筛选端点）当首页推荐**：匿名设备永远回
  同一批静态默认列表，且翻页不回传 session 换源重复——首页推荐必须走
  本节 bookmall 端点。

### 1.1 内容 tab 与子榜
顶部内容 tab 用 `selected_items` 切换，子榜用 `sub_selected_items`，
两者成对出现：

| 内容 tab | selected_items       | 子榜 sub_selected_items（部分）                                                                                   |
| -------- | -------------------- | ----------------------------------------------------------------------------------------------------------------- |
| 全部     | `all`                | `ranklist_hot_sc` 等 8 个（下表）                                                                                 |
| 真人剧   | `human`              | `human_hot_sc` / `human_hot_play` / `human_new_rank` / `human_hot_search` / `human_must_watch` / `human_followed` |
| 漫剧     | `comic_series_rank`  | `comic_series_hot_rank` / `comic_series_hot_play` / `comic_series_new_rank` / `comic_series_hot_search`           |
| AI剧     | `ai_playlet`         | `ai_playlet_hot_sc` 等 6 个                                                                                       |
| 演员     | `ranklist_celebrity` | 无子榜；**响应 video_data=0**（条目是演员形态），客户端剧集 UI 跳过                                               |
| 系列剧   | `series_album`       | `series_album_hot_sc` / `series_album_new_rank`（新季榜）                                                         |

「全部」tab 的 8 个子榜：

| 榜单   | sub_selected_items       |
| ------ | ------------------------ |
| 推荐榜 | `ranklist_hot_sc`        |
| 热播榜 | `ranklist_hot_play_sc`   |
| 臻果榜 | `ranklist_prestige`      |
| 预约榜 | `ranklist_subscribe`     |
| 新剧榜 | `ranklist_new_rank_sc`   |
| 热搜榜 | `ranklist_hot_search_sc` |
| 必看榜 | `ranklist_must_watch`    |
| 收藏榜 | `ranklist_followed`      |

### 1.2 筛选面板（panel_selected_items）
面板选中项用 `panel_selected_items` 传值，**单值**——
每次点击整组替换（女频→点古装后只剩 `cate_308`，不带 `gender_female`）：

- 行「综合」：总榜（不传参）/ `gender_female` 女频 / `gender_male` 男频
- 行「时代背景 / 主题情节 / 角色设定」：`cate_*`（古装=cate_308、
  逆袭=cate_739、萌宝=cate_28…）
- 漫剧子榜多一行「画风」：`style_*`（3d=style_1685…）

**选项表由响应随行下发**：`data.cell_view.cell_selector.outer_row.items[]`
（内容 tab）→ `sub_cell_selector.outer_row.items[]`（子榜）→
`panel_selector.inner_rows[]`（筛选行，`row_name` 行名、`selection_type=1`
单选、`items[].selector_item_id`，空 id = 总榜）。完整样本
`captures/rank-selector-schema.json`。我们的实现（`rank.rs
parse_cell_selector`）原样展开给前端渲染，不在前端硬编码选项。

响应：`data.cell_view.cell_data[]`（每块=1 条，`cell_name="小卡"`、`show_type=505`），
条目在 `video_data[]`：

- `title` 书名、`series_id`、`vid`、`cover`（HEIC，需转官网 webp 方案）
- `sub_title`（"玄幻·全200集"）、`sub_title_list[]`（分类标签）
- `score`（"8.0"）、`play_cnt`、`episode_cnt`、`duration`
- `rec_text_item.RecommendText`（"13707万最高热度"）
- `secondary_info_list[]`（"258.7万收藏"）
- `recommend_info`（JSON 字符串，含 `rank` 排名）
- `video_desc` 简介、`category_schema` 分类 schema JSON

## 2. 新剧推荐
```
GET /reading/bookapi/bookmall/cell/change/v1/      # 注意 v1/ 带斜杠，与排行榜不同
```

参数：`cell_id=7431550523368554558, selected_items=firstonlinetime_new,
cell_gender=2(全部)|1|0, change_type=1, client_req_type=1, limit=18, offset=0`

响应结构与排行榜相同（cell_data[].video_data[]）。

## 3. 上新日历（新剧页第二 tab）
```
GET /reading/user/subscribe/list/v1/
```

参数：`active_panel=6, gender_type=2, need_calendar_schema=true, tab_style=2, tab_type=5`

**切日期：`target_date=YYYYMMDD`**（`date` 等其它候选参数名全部无效）。
传它服务端只回该日条目，另附
`calendar_loc_info{start_pos,end_pos,down_has_more,up_has_more}`。

响应条目有**两种 schema**，服务端按请求形态分发：

| 形态 | 触发条件                            | 条目结构                                                                                                                                                                            |
| ---- | ----------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 嵌套 | 匿名请求（无 install_id Cookie）    | `subscribe_data.{series_id,title,vid,score,...}` + 顶层 `category/rec_tags/schedule_publish_time/is_online`                                                                         |
| 扁平 | 带 install_id Cookie 或 target_date | 字段直接在条目上：`item_id,name,cover,item_desc,sub_title_list[],category,categories,schedule_publish_time,expected_publish_time,is_online`；**无 vid**（点击走 seriesId 解析详情） |

首页（不带 target_date）返回默认日（今天）条目 + `calendar_schema.date_list`
（前后各一周）+ `default_date`；条目跨日分布时 `has_more/next_offset` 翻页。

新日历先独立拉面板：`tab_type=5, version=0, req_type=panel_only,
need_calendar_schema=true, offset=0, session_id=`。读取
`data.calendar_schema` 及根层 `SelectorRows`（小写别名 `selector_rows`）
的首行：`type, row_name, items[].{show_name, selector_item_id}`。
同日列表请求不带 `req_type`，用 `target_date, need_calendar_schema=false`；
全部不传选择，真人剧/漫剧用服务端下发的选择编码到 `select_items`
JSON 字符串，比如 `{"genre":["comic_series"]}`。切类重置分页；
续页分别使用响应的 `next_offset`、`calendar_loc_info.subscribe_offset`
及 `session_id`，不把两个 offset 当成同一个值。

必须由服务端按选择取数据。官方 APK 7.4.3.32 游客切到「漫剧」有独立内容，
桌面仅筛「全部」会漏剧。协议来自官方游客页面公开 Lynx 模板，并用 Mac
游客会话复核了日历面板的 `shortplay`、`comic_series`。旧服务缺少面板时
仍走原未筛选日历，不猜测剧集形式。

### 新剧预约（发现）

与上新日历同一列表端点，`tab_type=2, version=1, limit=10`，首页
`offset=0, session_id=`。先发 `req_type=panel_only` 读取根层三组
服务端选项：`genre`（体裁）、`gender`（受众）、`sort`（排序）。
按选择发 `select_items` JSON；有任一具体选择时，其余未选组保留空数组。
读取列表时不传 `req_type`，分页续传响应的 `next_offset/session_id`。
游客响应已核对体裁、受众、排序及卡片的 `expected_rec_text` 等字段。
单剧预约动作复用现有账号接口，不是个人「我的预约」的 `tab_type=13` 列表。

## 4. 找剧（筛选浏览）
```
POST /reading/distribution/category/landpage/v1/   # 与首页推荐同端点，JSON body
```

```json
{
  "client_req_type": 3,
  "filter_ids": "",
  "limit": 18,
  "need_selector_panel": false,
  "offset": 0,
  "req_scene": "default",
  "req_type": "only_content",
  "select_items": {
    "category_dim_epoch": [],
    "category_dim_role": [],
    "category_dim_theme": [],
    "gender": [],
    "genre": [],
    "online_time": [],
    "sort": []
  },
  "session_id": "20261003165900B053FA3876D73D9E20A0"
}
```

**翻页形态**：首页 `offset=0, session_id=""`，
响应下发 `session_id` + `next_offset`；第 2 页起 `offset=next_offset 游标递增`
且 **`session_id` 必须同值回传**（服务端按它记住筛选上下文）——用算术 offset +
空 session_id 翻页会让结果集换源（条数与官方 App 对不上的根因）。
`limit` 服务端按请求值发放（官方 18，我们用 20/页——20 条足额
返回且 next_offset 跟着走）。

筛选维度：`genre`(体裁) `category_dim_theme`(主题) `category_dim_role`(设定)
`category_dim_epoch`(背景) `sort`(推荐/最新上架/最高热度/最高收藏)
`gender`(受众 男频/女频) `online_time`(7/14/30/90 天内上新)。

**条目标记字段（`video_data[]` 内）**：`sub_title_list[]`
的 `data_type` 语义：**0=季文本**（「第1季」）、**3=分类**（「古装」，与
category_schema 重复）、**27=热度文本**（「1705万」，官方配火焰图标
`rec_icon_url`）——官方 App 剧名上方热度行/季角标同源。
**`tag_info`（对象）是官方运营角标**：`{text:"红果首发/新剧/爆剧…",
icon_url, enable, position}`（剧名前标签）；同名容器在 plan/v 里装的是
「第N季/同IP」。`recommend_info`（JSON 串）含 `rank`（当前列表位次）。

## 5. 搜索
```
GET /reading/bookapi/search/tab/v
```

参数：`query=丧尸, tab_type=11, count=100, offset=0, use_correct=true,
bookshelf_search_plan=4, need_personal_recommend=1`

翻页：`offset=N&passback=N&search_id={首响应返回的 search_id}`（综合 tab
首页只回 4~6 条，next_offset 顺延，第二页起 ~100 条/页）

**风控要求**：必须带有效 `install_id`（query 的 `iid` 与
Cookie 的 `install_id` 一致 + `ttreq` 票）。失效 id 的表现是 **HTTP 200 + 0 字节**
静默拒，且会连坐其他 reading 接口。请求头无 x-gorgon/x-argus/x-ladon
（reading 轻签名：`x-ss-dp + x-reading-request + lc` 即可，多带也能过）。

响应：`search_tabs[]`（tab_type: 综合=11 / 剧集=29 / 视频=30 / 讨论=31 /
小说=1 / 用户=27 / 听书=2）。综合 tab 的 `data[]` 每条含 `video_data[]` 剧集数据，
`has_more`/`next_offset` 控制翻页。

### 5.1 输入联想 `GET /reading/bookapi/search/suggest/v`
**查询词参数名是 `q`**（不是 search/tab 的 `query`），业务参数逐值对齐：
`q=女帝, bookshelf_search_plan=4, bookstore_tab=16, count=0,
need_personal_recommend=1, need_preload=true, search_source=1, tab_name=feed`。
reading 轻签名 + 匿名 cookie 可用。

响应 `data.query_result_v2[]` 每条：

- `name`（=剧名联想词）、`keyword`（=series_id）、`sug_abstract`
  （「第1季·玄幻·4105万热度」摘要行）
- `search_high_light.rich_text`：`<em>关键词</em>` 高亮形态
- `video_data{series_id, vid, cover(HEIC), title, video_desc}`——带它的条目
  可点击直拨播放；缺它的纯词条目只能回填搜索
- 旧版 `query_result`（纯词数组）与 `suggest_result`（null）同时下发，不用

## 6. 我的预约
```
GET /reading/user/subscribe/list/v1/
```

参数：`is_online=true(已上线)|false(待上线), limit=20, offset=0,
subscribe_offset=0, subscribe_order_type=0, swipe_type=0, tab_type=13`

登录后条目为扁平形态（`item_id/name/has_subscribed/schedule_publish_time/...`），
`data.online_total_count` / `offline_total_count` 是两栏计数。

## 7. 预约 / 取消预约
```
POST /reading/bookapi/search/uncover_subscribe/v
```

- **body 是 gzip 压缩的 JSON**（头带 `Content-Encoding: gzip`）：
  `{"item_id": <series_id>, "item_type": 1, "op_type": 1 预约 / 2 取消,
"shark_param": {埋点上下文，不校验}, "wish_list_all_del": 0}`
- query 只放设备指纹；reading 轻签名头（x-ss-dp/lc/x-reading-request）；
  **必须带登录 cookie**，响应 `code==0` 即成功
  （操作完记得还原用户的原代理）
- 响应可带 `subscribe_series_album_detail`（对象 map，键为请求的 `item_id` 十进制字符串），
  条目为 `{"RelatedAlbumID": "<系列剧集 ID 字符串>", "SeasonIndex": <整数季号>}`。
  `SeasonIndex <= 0` 视为未知季号；`RelatedAlbumID` 缺失/空白不弹整季确认。
  单季预约响应命中条目且 `RelatedAlbumID` 非空白时，官方弹「本季预约成功，为你预约该系列全部季？」确认。
- 用户确认整季后对**同一端点**再发一次请求：body 形状同上，
  `{"item_id": <RelatedAlbumID 正整数>, "item_type": 18, "op_type": 1,
  "shark_param": 同上, "wish_list_all_del": 0}`；该次请求不再触发二次确认。
  `RelatedAlbumID` 非正整数属于脏数据：本端直接拒绝，不发 `item_id=0` 的兜底请求。
- 取消预约只对当季发 `item_type=1, op_type=2`（不调 `item_type=18`）；取消响应仍带
  `subscribe_series_album_detail[item_id]` 条目时，官方据此提示系列预约已取消。
- 整季确认流程依据官方 APP 7.4.9.32 静态反编译（`SearchUncoverSubscribeResponse` /
  `SubscribeSeriesAlbumDetail` / `subscribe/d.java` 确认回调），非抓包实测。
- 「我的 → 预约」的行内取消沿用单条接口。「管理 → 删除选中」按 Android APK 的 `MineReservationViewModel.deleteSelected` 走 `POST /reading/user/subscribe/delete/v`。请求 `{"item_id":["<预约条目 ID>"],"not_del_item_id":[],"all_select":false,"is_online":<当前页签>,"tab_type":13}`。两个 ID 数组均为字符串（`DelUserSubscribeItemRequest`），不能转换成 JSON 数字。只删除显式选中的条目，不使用服务端全选。
- 批量取消的 ID 取列表每行外层的 `item_id`，不是已上线条目的 `subscribe_data.series_id`。写入响应 `code=0` 只表明请求已受理；「我的预约」从两个页签分别用新会话拉全并复核，只有原记录和剧集都不再出现才算已取消。分页不完整时不报成功。

## 8. 短信登录（passport 系）
```
POST /passport/mobile/send_code/v1/   mobile 密文 + type
POST /passport/mobile/sms_login/      mobile/code 密文 + csrf cookie
POST /passport/upsms/verify/          MFA 上行短信轮询（form body）
```

> 扫码登录不可用：抖音开放平台 10015（client_key 不放行 web 扫码）+
> passport 16（aid=8662 无 web 扫码权限）——服务端权限墙，仅短信登录
> （含 MFA 上行短信）可走。

- `mobile` / `code` 都是 **XOR(0x05) hex 密文**；mobile 密文须带
  **`+86` 国码前缀**（不带按残缺号处理）；`mix_mode=1`
- 发码响应 **Set-Cookie `passport_csrf_token`** = 会话绑定凭据，
  sms_login 的 cookie 带上它（body **不传** mobile_ticket）
- `type`：发码场景参数，1 与 3731 都受理
- 登录成功 Set-Cookie 下发会话全家桶：`sessionid`/`sid_tt`/`sid_guard`
  （60 天）/`uid_tt`/`odin_tt`/`d_ticket`/`passport_mfa_token` 等
- 参数放 query 还是 body form-urlencoded 均可（服务端都解析）；
  发码对格式合法的号不做真实性校验（179 虚构号也发码成功）
- 错码响应 `error_code=1202`（"验证码错误"，data.description 带文案）

**MFA 上行短信流程**（换设备/风险登录触发，error_code=2046）：

1. sms_login 返回 `data.biz_params.{passport_mfa_retry_tag, sms_code_key}`
   - `encrypt_uid` + `event_params{log_id,verify_reason,verify_scene}` +
     `common_params{copywriting_key,ies_safety_diversion_tag}` +
     `verify_ways[]`（`mobile_up_sms_verify` 项含 `channel_mobile` 通道号与
     `sms_content` 回复内容，如 回复 "YZ"）
     **通道号陷阱**：API 下发 `channel_mobile=9515211003`
     （宁夏银川 95 扩展号段）——**回复到它服务端收不到**，真实可回复
     通道是 `10691859839103`（运营商 106 网关，客户端内置号码）。
     我们已在 `login.rs real_upsms_channel` 做同款替换，未知号码透传
     （换号需重新抓包确认）。
2. 轮询 `POST /passport/upsms/verify/`：body 为 form（`biz_params` 是
   JSON 串 + 上述上下文字段 + 常量 `new_authn_sdk_version=1.1.31`、
   `request_tag_from=h5`，另有两个空值字段 `new_verify_flow=`、
   `verify_ticket=`）；`error_code=1045` = 等待用户回复短信。
   **MFA 会话绑定**：触发 MFA 的 sms_login 响应
   会 Set-Cookie `passport_mfa_token=<短token>`——轮询请求的 Cookie
   **必须带它**，缺了服务端永远回 1045（回复短信也没用）
3. 用户回复短信后轮询返回 `data.registered=true`（附 ticket，可忽略），
   **该响应再 Set-Cookie 一个新的长 `passport_mfa_token`**——重登请求
   必须带这个新值。**此时还没有会话**——再发一次 sms_login（原 code
   密文 + `passport_mfa_retry_tag` 明文 + `sms_code_key` **密文**）成功
   拿 cookie
4. 退出登录**无网络请求**（纯本地清账号）

## 会话有效期与 x-tt-token
- **sessionid 有效期 60 天**：`sid_guard = <sessionid>|<登录时间戳>|5184000|<Expires>`
  （5184000s = 60 天）。手机"登录一次在线很久"的直接原因。
- **续约**：客户端侧无任何 refresh/auth 端点（passport 路径只有
  send_code/sms_login/upsms）——token 里的 refresh 段不被主动使用，
  最可能是服务端对活跃用户在响应头滑动续期（未实证，可在 addon
  记录响应头验证）。过期后重新短信登录。
- **x-tt-token 双 token**：登录**响应头**下发 `00<access 195位>--<refresh
150位>-3.0.3`（Set-Cookie / body 里都没有）；请求带**前 56 位短形式**
  （`00`+sessionid+22 位），官方 App 每个请求都在场。我们已对齐：
  `AccountState.token` 落库 → `ApiEnv.x_tt_token` → `send_once` 注入头。
  旧账号该字段为空（不带），下次登录自动补上。
- 登录态完整凭据：sessionid / sid_tt / sessionid_ss（同值）+ sid_guard +
  uid_tt(_ss) + odin_tt + d_ticket + n_mh + session_tlb_tag 等 17 个 cookie
  （`extract_cookie_pairs` 全收，同名后值覆盖）+ x-tt-token 头凭据。

## 用户资料
```
GET /reading/user/info/v1/    ← lq 域（api5-normal-lq.fqnovel.com）+ 轻签名头 + 登录 cookie
```

- **host 陷阱**：这接口虽属 passport 语义，但挂在 reading 族统一的
  `api5-normal-lq.fqnovel.com`（`LQ_API_ORIGIN` + `api_call_reading`）。
  挂 novel.snssdk.com 上是 404。
- 响应 `data` 顶层含 `avatar_url` / `bg_img_url` / `name` / `screen_name`
  / `sec_user_id` 等；`user_info()` 已解析 avatar_url → `AccountState`。
- 另一来源：**sms_login 成功响应的 `data` 顶层同样带 `avatar_url`**，
  登录时直接入库，无需二次请求。
- 会话自检：`cargo test --lib probe_user_info_with_cookies -- --ignored
--nocapture`（`HG_LOGIN_COOKIES="k=v; ..."`），不发短信只读。
- 头像 CDN 是 `p3.douyinpic.com` / `p9-passport.byteacctimg.com`，前端
  CSP `img-src` 已含 `https:`，`<img>` 直连可显。

## 找剧筛选面板
```
POST /reading/distribution/category/landpage/v1/   # 与推荐流同端点
{"need_selector_panel":false,"req_scene":"default","req_type":"only_panel"}
```

- 响应 `data.selector_rows[]`：`{type, row_name, items:[{selector_item_id, show_name}]}`
- 八行：`genre`(体裁 short_play/comic_series/ai_series) `category_dim_theme`(主题 29)
  `category_dim_role`(设定 42) `category_dim_epoch`(背景 11) `sort`(推荐
  online_time/hot_score/hot_collect) `gender`(受众 1男/0女) `online_time`(时间 days_7/14/30/90)
  `duration`(长度 duration_0_60/60_120/120_plus)
- ⚠️ **面板按设备下发不齐**：匿名/带 cookie 档案都回 8 行，
  app 设备档案只回 7 行（缺 duration）。但 `select_items.duration` 服务端
  必认（duration_0_60 过滤生效），前端缺行时合成兜底（选项 id 以抓包为准）
- 内容请求（找剧/推荐流同款）：`client_req_type:3 + req_type:"only_content" +
limit:18 + offset + select_items`（每维单元素数组，空选给 `[]`）；
  `session_id` 首页空串、翻页回传
- 响应压缩：landpage 系是 **brotli**（抓包 jsonl 里 resp_body 是
  b64(brotli(JSON))，addon.py 的 safe_text 会 b64 保真）

## 相关作品·系列
```
GET /reading/bookapi/plan/v?book_id=<series_id>&from=detail_page_more_related
    &scene=10&offset=0&limit=0&need_personal_recommend=1&bookstore_tab=0
    &bookstore_tab_type=0&current_chapter_num=0&total_chapter_num=0&post_id=0
    &is_horizontal_screen=false     ← reading 族轻签名头，lq 域
```

- **懒加载**：打开 series 页不请求，点「相关推荐」tab 才发
- 响应 `data[]` cell 列表：`cell_name:"相关作品"`（14 条：同系列各季
  `tag_info.text`=第1季/第2季… + 同 IP 作品）与 `"猜你喜欢"`（可为空）
- 每项：`series_id/title/cover(~tplv-shrink:640:0.image，扩展名假、内容
JPEG，前端直连 <img> 可显)/score(字符串"8.0")/play_cnt/episode_cnt
(0=未上线→「即将上线」)/video_desc/tag_info.text 角标`
- 未上线（即将上线）条目卡片带「预约」钮（预约接口已有）
- 我们的落点：`detail.rs fetch_related_series` + `related_series` 命令 +
  详情页「相关作品·系列」卡片行（`series-detail-page.tsx RelatedWorks`）

## 详情页头部数据面
三个数据源拼出与官方 App 一致的头部（评分行/热度/徽标/选集时长）：

- **评分 = 剧评接口（9.0 的 series 形态）`data.extra.credibility_score`
  （JSON 数字 8.3）+ `credibility_score_count`（1247）**——与官方 App 头部
  「8.3分 1247人评分」逐一吻合。⚠️ 同响应 `extra.book_info.score` **恒为
  空串**（勿用它取评分）；`book_info.tags` 是书
  维度标签，与详情头部徽标也不是一套
- **红果热度值 = `video_detail`（第 6 节同端点）的 `hot_score`**（37860097
  → 头部「红果热度值3786万」）；同响应 `video_list[].duration`（秒）是
  选集格「02:35」角标
- 头部徽标行构成：季徽（secondary_infos data_type=0，高亮）+「全 N 集」
  （episode_cnt，前端合成）+ 题材（data_type=3）
- 数字格式化口径（对齐官方 App）：万/亿一位小数、整数省小数点
  （27.05万→27.1万、3786.01万→3786万；`formatCountPrecise`）
- **出品方 / 演职员 = `video_detail` 的 `data.video_data.main_creator_users[]`**
  （`base_info.{user_id,user_name,user_avatar}` + `user_tag.sub_title_list[0].text`
  出角色文案；⚠️ 匿名设备**该字段不返回**，登录态才有）。

  ⚠️ **`user_avatar` 是「签名 http」地址**：
  `http://p3-reading-sign.fqnovelpic.com/novel-pic/<hash>~tplv-s85hriknmn-jpeg-v1:144:0.jpeg?lk3s=...&x-expires=...&x-signature=...`
  ——服务端 http/https 都回 200（同一签名），但**浏览器侧 http 会被 CSP
  `img-src`（无 `http:`）与混合内容拦掉** → `<img>` 空白。所以 Tauri 壳这处
  必须过 `normalizeAvatarUrl`（http→https；见 `src/utils/image-url.ts`），
  与评论/弹幕/@/创作者档案头像同口径；漏一处就是「详情页创作者筹码没头像」。
  GPUI 壳不走浏览器 CSP，但仍须封面档位与预热一致（见 `.agents/skills/hongguo-dev/references/gpui.md` 已知坑「封面成品图」）。

## 9. 互动操作
全部 **body = gzip JSON**（`Content-Encoding: gzip`）+ reading 轻签名头 +
**登录 cookie + x-tt-token**；无强签名校验（旧 `x-reading-request`
也过，x-helios/x-medusa 不带也过）。响应 `code==0` 即成功。

**评论与弹幕在服务端是两套参数校验**：评论区 comment/list 用弹幕形态
（business_param 带弹幕字段 + server_channel=1000）会被拒（110001/103001），
弹幕形态（comment_source=601）不受影响——两族参数不可混用。

### 9.0 评论区列表 `POST /novel/commentapi/comment/list/{group_id}/v1/`
```json
{
  "aid": 8662,
  "business_param": { "book_id": "<series_id>", "need_count": true, "req_type": 0 },
  "comment_source": 4,
  "comment_type": 4,
  "compliance_status": 0,
  "count": 20,
  "cursor": "",
  "group_id": "<vid>",
  "group_type": 30,
  "server_channel": 18,
  "sort": 1
}
```

- 与弹幕形态（见第 5 节 danmaku_payload）的差异：business_param 只有
  `book_id/need_count/req_type` 三字段，`server_channel=18`（弹幕 1000）
- `need_count: true` 让响应 `common_list_info.total` 带评论总数
  （互动栏「💬 N」计数的数据源）
- 回复列表可用（独立端点 reply/list，见 9.0.1）

### 9.0.1 回复列表 `POST /novel/commentapi/reply/list/{comment_id}/v1/`
**路径参数是被展开的评论/剧评 id**（不是 group_id）。两个维度同一端点
但请求形态两套，逐字段照抄：

**单集评论维度**（group_type=30，`group_id`=vid）：

```json
{
  "aid": 8662,
  "business_param": { "book_id": "<series_id>", "need_count": false },
  "comment_id": "<comment_id>",
  "comment_source": 504,
  "comment_type": 4,
  "compliance_status": 0,
  "count": 10,
  "cursor": "",
  "group_id": "<vid>",
  "group_type": 30,
  "server_channel": 18
}
```

**剧评维度**（group_type=1，`group_id`=series_id）：

```json
{
  "business_param": { "book_id": "<series_id>", "need_count": true, "real_level": 2 },
  "comment_id": "<comment_id>",
  "comment_source": 501,
  "comment_type": 2,
  "count": 10,
  "group_id": "<series_id>",
  "group_type": 1,
  "server_channel": 34
}
```

- **两维度分叉点**：comment_source（504 评论 / 501 剧评）、comment_type
  （4/2）、server_channel（18/34）、顶层 aid（评论维度带，剧评维度不带）、
  compliance_status（只有评论维度带）、business_param（剧评多 `real_level:2`）
- **cursor 纪律**：评论维度首页是**显式空串**；剧评维度**首屏不带 cursor
  键**（与 comment/list 剧评形态同款纪律）。翻页都是把响应
  `comment_list_info.cursor` 的数字串（"10"/"20"…）原样回传；剧评维度
  `need_count` 首页 true、翻页 false（两维度同款）
- **响应结构与 comment/list 不同**：`data.{comment, comment_list_info,
extra, reply_list}`——分页在 `comment_list_info.{cursor,has_more,total}`
  （不是 common_list_info），条目在 `reply_list[]`（不是 data_list）
- **回复条目**：`{Common, expand, reply_id, reply_to_comment_id,
reply_to_reply_id, reply_to_user_info, stat, sub_reply, user_action}`——
  ⚠️ 回复体在键名**大写的 `Common`** 下（上游序列化怪癖，解析兼容大小写）；
  `Common.content.text`（含 `[表情]` 代码）、`Common.user_info.base_info`、
  `Common.create_timestamp`；点赞数在顶层 `stat.digg_count`、我的点赞态在
  顶层 `user_action.user_digg`（不在 Common 里）
- `reply_to_user_info.base_info.user_name` 是被回复人昵称（「回复 @xxx」）；
  `reply_to_reply_id` 非空 = 这是对「回复」的回复（多级）
- 列表数据源（数据面字段）：`expand.score`/`score_suffix_text` 也在
  `data.comment.expand`（剧评本体）在场

### 9.0.2 回复的点赞 = 评论点赞同款
对一条**回复**点赞就是 9.2 的评论形态（`object_type=8`、`comment_type=4`、
business_param 带 shark_param），`object_id` 传 **reply_id**。无独立端点。

### 9.1 视频点赞 / 取消 `POST /novel/articleapi/do_action/v1/`
```json
{
  "action_category": 1,
  "action_reason_remark": "like_click",
  "action_type": 3,
  "business_param": {
    "book_id": 0,
    "has_aigc_content": false,
    "modify_count": 0,
    "shark_param": {
      "enter_from": "MainFragmentActivity",
      "page_list": "MainFragmentActivity",
      "previous_page": ""
    },
    "video_id": "<series_id>"
  },
  "object_id": "<vid>",
  "object_type": 6
}
```

- `action_type`：**3 点赞 / 4 取消**；`object_type=6`（视频），`object_id=vid`（分集）
- `business_param.video_id` 填的是 **series_id**（字段名与语义不符，照抄）
- 点赞计数在响应 `action_cnt_data["<vid>"]`（服务端延迟统计，常为 0，别信）

### 9.2 评论点赞 / 取消 `POST /novel/commentapi/comment/do_action/v1/`
```json
{"action_type":8,"business_param":{"shark_param":{...}},
 "comment_type":4,"object_id":"<comment_id>","object_type":8}
```

`action_type`：**8 点赞 / 9 取消**；`object_type=8`（评论对象）。
注意与 9.1 是**不同路径**（commentapi vs articleapi）。
响应 `code=0, data=null`；对**回复**点赞也是这形态（object_id 传
reply_id，见 9.0.2）。

### 9.2.1 剧评点赞 / 取消
同端点换剧评形态，**三处与评论点赞不同，照抓包别合并**：

```json
{
  "action_type": 8,
  "business_param": {},
  "comment_type": 2,
  "object_id": "<review_id>",
  "object_type": 2
}
```

- `object_type=2`（评论是 8）、`comment_type=2`（评论是 4）、
  **`business_param` 是空对象**（评论带 shark_param）
- 取消点赞 = `action_type: 9`，其余不变

### 9.3.0 弹幕拉取滚窗协议 `POST /novel/commentapi/comment/list/{vid}/v1/`
弹幕形态（`comment_type=20 / comment_source=601 / server_channel=1000 /
group_type=30 / count=90`）不变，但**不是一次拉全，是 30 秒窗滚动**：

- **首窗**：`business_param.start_offset_time` = 起播位置（ms），
  `cursor=""`；`business_param` 只有
  `book_id / start_offset_time / playlet_item_duration / need_danmaku_guide_type:[]`
  四键，`playlet_item_duration` 是**本集真实时长**（video_model 的
  video_duration，例 199000）
- **推进**：响应 `common_list_info.cursor`（JSON 串）**原样回传**，请求
  `start_offset_time` 推进到其 `end_offset_time`（[0,30000) → 下窗 30000）；
  每到窗口边界拉下一窗（+30s 一发）
- cursor 内带 `danmaku_window_count`（每窗弹幕数，服务端下发）
- ⚠️ **设备风控分决定弹幕量**：`x-medusa`/`x-helios` 是被服务端真实校验
  的风控头（换值/去掉即拒；x-ladon/x-argus 不校验）。我们的
  签名占位实现整包自洽能过验签，但被判低信任档——**每窗只回少量条目即
  has_more=false**（热剧 6~45 条/窗；官方真机 55 条起步且按窗口
  计数 200+）。逐窗滚动拉取下每窗都有产出，仍优于一次拉全；全量需真
  medusa 载荷（native 风控 SDK，暂无路线）
- ⚠️ 传输形态（登录态/Cookie/gzip body/klink_egdi/设备档案/UA）与弹幕量
  **全部无关**——分流只在签名头内容本身

### 9.3 弹幕 / 评论发送 `POST /novel/commentapi/comment/add/v1/`
```json
{
  "aid": 8662,
  "business_param": {
    "book_id": "<series_id>",
    "ignore_urge_rule": false,
    "offset": 128912,
    "shark_param": {
      "aid": "8662",
      "enter_from": "MainFragmentActivity",
      "page_list": "MainFragmentActivity",
      "previous_page": "",
      "type": "short_play"
    }
  },
  "commit_source": 1500,
  "data_type": 20,
  "group_id": "<vid>",
  "group_type": 30,
  "text": "..."
}
```

- 与拉取同一评论体系：`group_id`=vid、`group_type=30`、`book_id`=series_id
- **弹幕与普通评论只差三个字段**：

|                       | 弹幕        | 评论 |
| --------------------- | ----------- | ---- |
| data_type             | 20          | 4    |
| commit_source         | 1500        | 3    |
| business_param.offset | 播放位置 ms | 0    |

- **评论形态（data_type=4）business_param 另有四字段**：
  `has_aigc_content:false`、`log_extra:{}`、`preset_text_id:""`、
  `text_feature:{}`，且 shark_param 是**素形态**（不带 aid/type——那俩是
  弹幕专属）。带旧形态也能过，但按抓包原样对齐防风控收紧
- 响应 `data.comment_info.comment_id` 是新评论的 id（发弹幕成功后本地
  乐观插入用 `expand.offset_time = offset`）

### 9.3.2 剧评（整剧评论）列表 + 发送
**列表** = 同端点换形态：`POST /novel/commentapi/comment/list/<series_id>/v1/`，
body 与 9.3 拉取同族但维度换剧：`group_id=<series_id>`、`group_type=1`、
`comment_source=1`、`comment_type=2`、`server_channel=34`、`count=10`、`sort=1`、
business_param 照抓包全量。**首屏不带 cursor 键**；翻页回传上一页响应
`common_list_info.cursor` 的 JSON 串原样：`{"session_id":"…","offset":10}`
（每页 +10，服务端按 session 维持上下文）。

响应：`common_list_info.{total, has_more, cursor, log_extra}` +
`data_list[].{comment, data_type}`；每条评分在 `comment.expand.score`
（**十分制字符串**，"7"/"9"/"10"）与 `comment.expand.score_suffix_text`
（"观看1小时后点评"——官方按观看时长生成的后缀）；列表级
`data.extra.book_info.score` = **剧均评分**（"8.6"；空串 = 暂无评分）、
`data.extra.score_cnt` = 评分人数、`collectors_count`。

**发送** = `POST /novel/commentapi/comment/add/v1/`，形态与评论/弹幕完全
不同（照抄抓包，一个字段都别改）：

```json
{
  "business_param": {
    "aigc_template_id": "",
    "aigc_template_text": "",
    "book_id": "<series_id>",
    "comment_tag_list": [],
    "from_famous_comment_id": 0,
    "has_aigc_content": false,
    "ignore_urge_rule": false,
    "is_confirm_request": false,
    "offset": 0,
    "read_item_cnt": 0,
    "score": 10, // ★ 十分制评分（5 星 ×2）随发送走
    "support_para_audio_play": false,
    "text_feature": {},
    "video_is_muted": 0
  },
  "comment_type": 0, // 评论 4/弹幕 20——剧评是 0
  "commit_source": 12, // 评论 3/弹幕 1500/回复 9——剧评是 12
  "data_type": 2, // 评论 4/弹幕 20——剧评是 2
  "group_id": "<series_id>",
  "group_type": 1,
  "image_data": [],
  "rich_text": [],
  "text": "…"
}
```

**发送侧不得混入列表侧参数**（comment_source/comment_type/server_channel）
或回复侧 `commit_source=9`：服务端返回 **103008「无社区功能」**——报错
语义与参数错误毫无关系，只能逐字段对照抓包排除。

### 9.3.1 回复 `POST /novel/commentapi/reply/add/v1/`
回复**不走 comment/add 带回复字段**，是独立端点。body 与评论形态同构，
另加顶层 `reply_to_comment_id`（被回复的评论 id）；回复「回复」再加
顶层 `reply_to_reply_id`（被回复的那条回复 id，多级同端点，两维度同款）。
差异字段：`commit_source: 9`（评论 3 / 弹幕 1500）。

**响应是完整回复对象回显（重要）**：`data.reply` 与
reply/list 条目**同构**——`Common.{content.text, create_timestamp,
user_info.base_info.{user_id 数字, user_name, expand_user_avatar}}`、
`stat`、`user_action`、`reply_id`、`reply_to_*` 全带（user_tag 还带
「我」标记）。官方 App 把这个对象**直接插进回复列表**当 UI 数据源
——只取 reply_id 手拼条目会缺头像/昵称/userId（删除按钮判定失效），
效果与官方 App 两样。comment/add 同理：
响应 `data.comment_info` 是完整评论对象（含 `expand.score` 剧评评分
回显），前端直插列表。

**剧评回复**——同端点换剧评
形态，与单集评论回复的差异照抄：

```json
{
  "business_param": {
    "book_id": "<series_id>",
    "from_famous_comment_id": 0,
    "has_aigc_content": false,
    "ignore_urge_rule": false,
    "is_confirm_request": false,
    "log_extra": {},
    "offset": 0,
    "read_item_cnt": 0,
    "score": 0,
    "support_para_audio_play": false,
    "text_feature": {},
    "video_is_muted": 0
  },
  "commit_source": 13,
  "data_type": 2,
  "group_id": "<series_id>",
  "group_type": 1,
  "reply_to_comment_id": "<review_id>",
  "text": "…"
}
```

- `commit_source=13`（评论回复 9 / 剧评本体发送 12 / 剧评回复 13——
  四个值各管一摊，别混）；`data_type=2`、`group_type=1`
- **顶层不带 aid**（评论维度回复带 `aid:8662`，剧评维度不带）
- business_param 是剧评发送同款全量字段组，`score` 恒 0（评分只随
  剧评本体走）；回复「回复」加顶层 `reply_to_reply_id`
- 表情以 `[名字]` 文本码直接进 `text`（`[爱慕]` 入库原样），
  服务端无表情特殊字段

### 9.3.3 删除自己的评论 / 剧评 / 回复 `POST /novel/commentapi/comment/del/v1/`
```json
{ "comment_id": "<id>", "data_type": 9, "service_id": 2 }
```

- `data_type` **恒 9**（删除语义，与发送侧 data_type 无关）
- `service_id`：**2 = 剧评，4 = 评论/回复**（与列表响应里
  `common.service_id` 的取值同源）
- 响应 `code=0` + `BaseResp.StatusCode=0` 即成功，data 为 null

### 9.4 收藏（追剧/书架）`POST /reading/bookapi/bookshelf/video/update/v`
```json
{"is_cancelled":false,"shark_extra":{...埋点},
 "update_bookshelf_video_list":[{"book_id":"<series_id>","book_type":2,
   "modify_time":1791202503400,"video_shelf_operate_type":0}]}
```

- `video_shelf_operate_type`：**0 收藏 / 1 取消**。取消时使用书架返回的原始
  `book_id`（未提供时用 `series_id`）和该条目的 `book_type`，不将混合类型
  统一改写为 2。APK 的同步队列逐条携带类型；真实书架也可返回 3、4。
- shark_extra 其余字段：`inactive_type:"0"`、`is_active_behavior:"true"`
  （字符串形态，与 enter_from 等并列）
- 列表查询是配套的 `GET /reading/bookapi/bookshelf/video/list/v?target_user_id=`
  （target_user_id = 登录 uid；`data.video_shelf_info[]` 是书架快照）。
  批量取消后以重新拉取的完整快照确认每条记录都已消失；不能以更新接口
  `code=0` 直接判为删除成功。

### 9.4.1 观看进度云上报
2026-11-10 官方 APK 的《全球死考》匿名观看上报均走
`api5-normal-sinfonlinea.fqnovel.com`。触发事件见 9.4.2。

**`POST /reading/bookapi/read_history/update/v`** —— `book_id`/`vid` 是
JSON **数字**（精度内直接发数字）：

```json
{
  "update_datas": [
    {
      "book_id": 7690797206416133145,
      "book_type": 2,
      "chapter_index": 0,
      "current_play_position": 10000,
      "digged_count": 0,
      "duration": 0,
      "episode_cnt": 0,
      "is_delete": false,
      "is_interactive_game": false,
      "is_listen_mode": false,
      "is_multi_season": 0,
      "meet_guide_comment_tag": false,
      "origin_novel_book_id": 0,
      "player_accumulate_total_time": 10000,
      "read_timestamp_ms": 1791266476339,
      "recent_reads": 0,
      "retain_video_play_time": 0,
      "season_index": 0,
      "series_play_cnt": 0,
      "tone_id": 0,
      "update_timestamp_ms": 1791266476339,
      "use_soft_delete": false,
      "user_digg": false,
      "user_playlet_comment_flag": false,
      "vid": 7690802329313872921,
      "vid_index": 1
    }
  ]
}
```

**`POST /reading/bookapi/read_progress/upload/v`** —— `book_id`/`item_id`
是**字符串**：

```json
{
  "books": [
    {
      "book_id": "7690797206416133145",
      "book_type": 2,
      "channel_id": 0,
      "check_timestamp": false,
      "cur_channel_id": 0,
      "current_play_time": 10000,
      "is_listen_mode": false,
      "is_local_book": false,
      "item_id": "7690802329313872921",
      "listen_and_read": false,
      "page_index": 0,
      "page_progress_rate": 0,
      "paragraph_offset": 0,
      "player_cumulative_total_duration": 10000,
      "progress_type": 0,
      "read_timestamp_ms": 1791266476339,
      "tone_id": 0,
      "vid_index": 0
    }
  ]
}
```

- **匿名播放**的 `read_history/update` 发送 **1 基集号**，官方 App 实抓首集、ep13 分别为 1、13。
  **登录账号**的历史更新发送 **0 基索引**，列表与删除也是 0 基。2026-11-13 在隔离 Tauri 实例登录后实播末集：内部第 786 集发送 785，列表原值返回 785；下一季第 1 集发送并返回 0，客户端分别解析为 786/786 与 1/250。相同 vid 与更新时戳吻合；上报后首次列表仍返回旧值，稍后才可见新记录，不能用一次立即读取判断写入结果。
  `read_progress/upload` 通过 `item_id` 标识短剧分集，实抓首集与 ep13–21 的
  `vid_index` 都是 0。
- 两条匿名请求都用当前设备的 MetaSec v5 会话和 Cronet 六头，`read_history/update` 的 `update_timestamp_ms` 为 0。片内位置与累计播放时长分别记账。
- 官方匿名切到《全球死考》第 13 集时曾上报当前位置 0、累计 20,563 毫秒。连续复测同样在位置 0 上报累计 15,559 毫秒；回到第 13 集时上报已保存的位置 40,522 毫秒，累计为 72,097 毫秒。

### 9.5 互动状态列表 `GET /reading/ugc/action/mget/v`
query 业务参数：`action_type=3, count=100, offset=0,
object_type_list=6,15,10`。返回**用户互动过的视频列表**（不是单集查询）：
`data.mixed_data_list[].video_data{vid, series_id, user_digg, digged_count,
user_digg_timestamp_ms, video_detail{followed, followed_cnt, series_title}}`。
用途：打开播放页时 best-effort 回显「已赞/已追」状态（列表 100 条内匹配
vid / series_id）；单集精确查询接口未抓到。

### 9.6 表情域
官方评论输入框的表情面板已是**四档**（面板图标：🔍 搜索 / 😀 系统表情 /
♡ 自定义 / GIF 第三方）。前三档与发送形态逐条如下。

#### 9.6.1 表情列表 `GET /reading/ugc/comment/emoticon/v`
query 业务参数：`count` / `offset` / `search_type` / `keyword`（`keyword` 仅
搜索档与自定义档带）。`search_type` 四档：

| search_type | 官方面板 tab id | keyword | 抓包实证 |
| --- | --- | --- | --- |
| 1 | （搜索页，独立入口） | 用户输入（**带 `+` 前缀 = 前缀匹配**） | 逐字输入时抓到 `+c` → `+ca` → `+cat` |
| 2 | 服务端动态 tab（GIF） | 无 | `count=100&offset=0`，`has_more=true&next_offset=100`（分页） |
| 3 | `emoticon` | 无 | `count=99&offset=0`；**收藏前后都返回空列表**，面板无对应入口 → 本仓不实现 |
| 4 | `profile`（♡ 我的表情） | `profile`（恒定） | `count=49&keyword=profile&offset=0` |

- 官方每次打开表情面板会**并发**拉 2 / 3 / 4 三档（同一毫秒发出）
- APK 逆向（`KmpSaasEmojiViewModel`）确认固定 tab id 是
  `emoji`（本地系统表情，**无网络请求**）/ `profile` / `emoticon`，其余 tab
  由服务端下发
- ♡ 档（`search_type=4`）是**我的表情**：我上传的与我收藏的在**同一列表**

响应 `data`：`{info_list:[...], has_more:bool, next_offset:int}`。条目字段：

```json
{
  "id": "6996174263220784397",
  "web_uri": "https://p26-im-emoticon-sign.byteimg.com/xxx~tplv-3jr8j4ixpe-resize:450:450.jpeg?lk3s=…",
  "dynamic_url": "https://p26-im-emoticon-sign.byteimg.com/xxx~tplv-3jr8j4ixpe-resize:450:450.gif?lk3s=…",
  "width": 450, "height": 450, "format": "", "image_type": 2,
  "thumb_nails": [{"web_uri": "", "dynamic_url": "…resize:100:100.gif", "width": 100, "height": 100, "format": ""}],
  "image_name": ""
}
```

- `image_type`：**1 = 静态图 / 2 = 动图**（第三方 GIF 档恒 2）
- `format` 与 `image_name` 官方条目**恒空串**（别当缺省值省掉）
- 自定义表情（`search_type=4`）的条目另带 `expand_web_url`（展开大图）
- 官方面板在第三方档顶部标注「内容来自于第三方」

#### 9.6.2 图片上传 `POST /reading/reader/upload/picture/`
- query：`need_encrypt=0`
- body：**multipart/form-data**（**不 gzip**——reading 族其余接口才 gzip），
  字段名 `picture`，`Content-Type: application/octet-stream`，
  `Content-Transfer-Encoding: binary`，带 `Content-Length`
- 响应：`{"code":0,"web_uri":"tos-cn-i-<bucket>/<hash>",
  "data":"https://p0-reading-private.fqnovel.com/…~tplv-s85hriknmn-jpeg.jpeg?lk3s=…&policy=…"}`
  ——`data` 是可直接引用的完整签名 URL（评论 `image_data.web_uri` 填它），
  `web_uri` 是对象 key

#### 9.6.3 添加 / 删除「我的表情」 `POST /reading/ugc/comment/emoticon/collect/v`
body（**扁平** JSON，6 个字段恒在场；gzip；官方按 key 字母序序列化）：

```json
{"collect_type":1,"image_height":449,"image_id":"7305929666710342938",
 "image_type":2,"image_url":"https://p26-im-emoticon-sign.byteimg.com/…webp?…",
 "image_width":425}
```

三种场景形态：

| 场景 | collect_type | image_id | image_url | image_type |
| --- | --- | --- | --- | --- |
| ♡ 档「+」上传本地图片 | 1 | `""` | 9.6.2 返回的 `data` 完整签名 URL | 1 |
| 长按表情 / 长按评论附图「添加到表情」 | 1 | **源表情 id** | 该表情的静态 URL | 1 / 2 |
| 长按 ♡ 档里的表情「删除表情」 | 2 | 我的表情 id | 我那份表情的 `web_uri` | 1 / 2 |

- `image_url` 取值照官方 `ImageData` 拼接规则（`oi2.s.o`）：
  `dynamic_url ?: web_url ?: web_uri`（`expand_web_url` 不参与）。
  收藏动图表情传的仍是**静态** `web_uri`（`image_type` 仍是 2）
- 响应：添加回 `data.image_data` = 落库后的表情对象（带 `id` 与
  `expand_web_url`）；**删除回 `data.image_data: null`**（没有可回显对象）
- 官方 UI 入口：面板内长按表情、长按评论里的附图 → 弹「添加到表情」；
  长按 ♡ 档里的表情 → 弹「删除表情」（删除还要二次确认「确定删除表情吗？」）
- **删除也是同一端点**（`collect_type=2`），没有独立删除接口
- 官方 ♡ 档的「上传自定义表情」= **上传（9.6.2）→ 收藏（9.6.3）**两步
- 重复收藏服务端会拒：回 `{"code":101066,"message":"已添加过该表情"}`；
  另一种形态是 `code=0` 但 `data.image_data` 为空（表情已在 ♡ 档里，
  服务端不回显）。两种都按「服务端拒绝」处理，错误原文透传给用户

#### 9.6.4 评论附图（`comment/add` 的 `image_data`）
评论发送（9.3，`data_type=4`/`commit_source=3`）在附图时 body 顶层多
`image_data`，表情类另带 `business_param.emoji_scene_type`：

```json
{
  "commit_source": 3, "group_id": "<vid>", "group_type": 30, "data_type": 4, "text": "",
  "image_data": [{
    "web_uri": "…", "width": 196, "height": 196, "format": "", "id": "6996174263220784397",
    "dynamic_url": "…", "image_type": 2,
    "thumb_nails": [{"web_uri": "", "width": 100, "height": 100, "format": "", "dynamic_url": "…"}],
    "image_name": ""
  }],
  "business_param": { …, "emoji_scene_type": 2 },
  "aid": 8662
}
```

| 场景 | `image_data` 条目 | `emoji_scene_type` |
| --- | --- | --- |
| 系统表情（😀 档） | **不带**（纯文本码 `[微笑]` 进 `text`，服务端无表情字段） | — |
| 第三方 GIF（GIF 档） | 表情对象全量（`id`/`dynamic_url`/`thumb_nails`/`image_name` 在场，`image_type=2`） | **2** |
| 自定义表情（♡ 档） | 表情对象全量（`image_type=1`，另带 `expand_web_url`） | **4** |
| 本地图片（输入框「图片」钮） | 只有 `web_uri`（= 9.6.2 的 `data`）+ 宽高 + `format` + `image_type=1` | **不带** |

- **本地图片是「发表时才上传」**：选图后**无任何请求**，点发表才打
  9.6.2，再带 `image_data` 发评论
- 响应 `data.comment_info.common.content.image_data_list.image_data[]` 回显
  附图（另带 `expand_web_url` / `web_url` 缩略形态 `-image-v1:300:0.heic`）；
  纯图片评论的 `text` 为空串（`content_type=2`）

### 9.4.2 上报时机与历史页口径
官方 APK 7.4.3.32 匿名会话，实测《全球死考》第一季第 1、13、14 集及第二季首集：

- 首次进剧发 `read_history/update` 和一集的 `read_progress/upload`，位置与累计都可为 0。
- 切集、回访只更新新集历史，起点可以是 0 或该集已保存位置。回到第 13 集没有再次请求单集模型。
- 暂停、恢复、打开选集面板、拖动及连续播放 65 秒期间没有出现额外的历史或进度请求。播放累计时长随实际播放增加，跳转目标位置单独处理。
- 播放一段后离开播放器，先更新当前集历史，再把已看过的各集最新进度合批发送。实测长播退出发了 3 集，约 9 秒退出发了 2 集，约 3 秒回访退出没有新增请求。Tauri 用 5 秒实际播放作为短退出门槛，精确边界尚未实测。
- 用「系列剧」切到另一季，先更新旧季当前集历史，再更新新季选中集历史，最后上传进度批包，新季在前，旧季在后。新季初播的位置与累计均为 0。切回原季时续播第 14 集的 15,514 毫秒位置，累计 197,722 毫秒。两个方向的请求均返回 `code=0`。

以下节拍来自参考桌面端 v1.1.6（提交 `7800cf43f`），仍用在桌面原有登录态逻辑中：

- **起播 5s 首报**：成对双接口，`current_play_position` 恰为 5000；
- **每 ~60s 播放时长**：仅 `read_progress/upload`（暂停期间不计时）；
- **暂停**（含开选集面板这类 UI 引发的暂停）：成对双接口，当前进度；
- **切集**：旧集成对上报收尾位置 + 新集 `read_progress/get`，新集开播后
  自己的 5s 里程碑再报；
- **关窗口不上报**（最后一条流量就是最后事件的上报，无 close flush）。

原有桌面节拍（
`src/features/player/hooks/history-cadence.ts` ↔
`crates/hongguo-gpui/src/home/history_cadence.rs`）：**上报心跳与 5 秒落盘
节流解耦**，按播放位置判定节拍——新剧起播 5s 首报；**同剧切集立即报新集**
（历史行按剧聚合）；之后每 60s 一拍（暂停不计时）；回跳（以及 >60s
的前跳）立即补；暂停、切集和退出收尾（仍守 <5 秒不建行的门槛）。Tauri 匿名会话使用上面的 APK 实测口径。两种模式都保留每次播放位置采样，落盘独立节流。
上报落定后把 `watch-history` / `local-history` 查询标记过期但**不立刻重拉**
（`refetchType: 'none'`），历史页下次打开必拉新行。

> 为什么不能挂在落盘/帧事件上：首报会被 5 秒落盘
> 窗口量化到 5–10 秒；而「每 60s 一拍」的计数只在真正上报时自增，恒定卡在
> 1，长集播放时云端进度整集停在首报值。

「历史」页筛选口径：**已看完 = episode_cnt>0
且已看到最后一集**（`vid_index+1 >= episode_cnt`），与片内进度无关；
未看完取反；搜索为纯客户端标题过滤（placeholder：搜索看过的剧/收藏的剧/
点赞的剧/预约的剧）。

## 抓包数据文件
抓包工作流在仓库 `captures/`（gitignore，持久保留）：

- `addon.py`：mitmproxy dump 脚本（目标域名过滤，输出 JSONL，
  `MITM_OUT` 可覆盖输出路径）；`flows-YYYYMMDD.jsonl` 为按日抓包产物
  （请求头/参数/响应 body b64+brotli）。
- `audit.py`：参数对齐审计——新接口/改接口必须先跑它逐字段对齐：
  `python captures/audit.py [接口名过滤词]` 输出每个接口抓包在场的
  query/form body 字段/cookie 键/关键头。addon 存的 cookie 是逗号分隔
  （audit 已兼容）；`d_ticket` 是服务端历史下发凭据（本仓无来源），
  不算丢参。

1. `mitmdump -p 8080 -s captures/addon.py`（pip 装 mitmproxy ≥12；
   首次运行在 `~/.mitmproxy/` 生成 CA 并信任进系统——macOS 钥匙串 /
   Windows 证书存储）
2. 官方 App 走模拟器抓包：`adb push captures/hg-capture-apply.sh
   /data/local/tmp/` + `adb shell sh /data/local/tmp/hg-capture-apply.sh`
   应用 CA bind-mount + 封 QUIC（重启模拟器后重跑），再
   `adb shell settings put global http_proxy 10.0.2.2:8080` 指向 mitmdump
3. `python captures/ui.py dump|tap|shot` 驱动模拟器 UI（uiautomator；
   截图用 `adb pull` 落盘，**别用 PowerShell 重定向**——它会改写二进制）
4. 抓到的流量用 `python captures/flow.py <关键词> [--full]` 查（按端点/
   域名过滤，打印 query/body/响应）

⚠️ **模拟器 CA 装不上时的三个坑**（症状都是 mitmproxy
侧 `Client TLS handshake failed … does not trust the proxy's certificate`）：

1. **信任库真实路径是版本化 APEX**（`/apex/com.android.conscrypt@<版本>/cacerts`），
   未版本化的 `/apex/com.android.conscrypt/cacerts` 在本机镜像上是**空壳目录**，
   且 bind 到它会失败（脚本按通配符取真实目录）；
2. **CA 文件权限要 644 + root:root**——从 `/sdcard` 复制来的证书带
   media_rw 的 660 属主，App 进程读不到（日志里是
   `DirectoryCertificateSrc: … open failed: EACCES`）；
3. **SELinux 标签要 chcon 成 `system_security_cacerts_file`**——拷进
   `/data/local/tmp` 的默认标签是 `shell_data_file`，App 同样读不到。
# 红果官方 App API 端点清单
> 官方 APK（com.phoenix.read）静态提取的全量路径清单（1302 条，含本项目
> 未接的接口域）见 [`hongguo-apk-endpoints.md`](hongguo-apk-endpoints.md)——那份只是
> 路径在场，参数/签名/响应口径仍以本文件抓包为准。

## 0. 公共约定与设备身份
**版本身份**（全仓唯一出处 `hongguo-signer::device` 常量）：

- 业务请求：`version_code/update_version_code/manifest_version_code` 取
  `APP_VERSION_CODE_STR`、`version_name` 取 `APP_VERSION_NAME`
  （常量唯一出处 `crates/hongguo-signer/src/device.rs`）、`pv_player` 与
  version_code 同值。
- UA（`video_ua()` 产出）：
  `com.phoenix.read/{APP_VERSION_CODE_STR} (Linux; U; Android 14; zh_CN; Xiaomi 14; Build/UKQ1.230804.001;tt-ok/3.12.13.20)`。
  UA 尾段是匿名风控闸门：匿名请求必须用 `tt-ok/…` 尾段，
  `Cronet/TTNetVersion:…` 旧尾段会被静默拒。
- 公共头：`passport-sdk-version: 5051452`、`x-vc-bdturing-sdk-version: 4.0.3.cn`、
  `sdk-version: 2`、`x-ss-req-ticket: {ms}`。`x-tt-request-tag` 与 `x-tt-dt`
  业务请求**不带**，匿名带上会被静默拒。

**设备身份两态**：

| | 匿名档案 | 注册档案 |
| --- | --- | --- |
| 档案字段 | cdid + 机型指纹（无 iid/device_id/openudid） | cdid/openudid/device_id/iid + ttreq 票 |
| cookie | 必须零 cookie（自报未知 install_id 反而被拒） | `install_id={iid}; ttreq={票}`（同源，注册响应 Set-Cookie 下发） |
| 能力 | 信息流/搜索/详情可读，**不可取流**（顶栏 tab 面不同，feed 无短剧 tab） | 全量可用（含取流，见「取流端点」节） |

**设备注册 `POST log5-applog.fqnovel.com/service/2/device_register/`**（实现
`hongguo-api::register`；TNC 把字面量 `log.snssdk.com` 派发到
`log5-applog.fqnovel.com`。版本身份钉 `REGISTER_VERSION_*`，代际标记
`REGISTER_REGIME = "75132:4.3.2-rc.44.2-bugfix"`。**applog 裸形态：无签名五件套**——
官方由 bdinstall SDK 发出、本不带业务签名）：

- 入参 query（2026-11-10 官方 7.4.3.32 实抓）：依次为 `req_id`、
  `tt_data=a`、`cronet_version=8d40f833_2026-03-03`、
  `ttnet_version=4.2.243.31-douyin`、`use_store_region_cookie=1`。
  同一次注册重试沿用 URL 和加密 body 内的 `req_id`。
- 入参头：`User-Agent: {register_ua()}` +
  `content-type: application/octet-stream;tt-data=a` +
  `log-encode-type: gzip` + `x-ss-req-ticket: {ms}` +
  `x-vc-bdturing-sdk-version: 4.0.3.cn` +
  `x-neptune: -8|50:51:59:30:40:47:49:39` + `x-ss-stub: {body MD5 大写}`；
  零 cookie；8 秒超时。bdinstall 本体只强制 `Content-Type`，其余由 TTNet
  拦截层补。
- 入参 body：TT-Encrypt V5 包注册口径指纹 JSON。加密格式（实现
  `tt_encrypt_v5_full`，逐字节锁 `tt_v5_reproduces_accepted_body`）：
  - `packet = magic("tc\x05\x10\x00\x00") ‖ salt(32 随机) ‖ AES-128-CBC(PKCS7(payload))`
  - `derive(salt) = sha512(sha512(salt) ‖ ORD_LIST(64))`；`key =
    derive[0..16]`、`iv = derive[16..32]`（**包内无 IV 字段，iv 不上线**）
  - `payload = sha512(gz) 完整 64 字节 ‖ gz`；gzip 头 XFL/OS 覆写 `00/00`
- 注册 JSON 关键字段（全表见 `register_json_str`；版本身份与构建字段已按 7.5.1.32 APK 校正）：
  版本身份 `75132/7.5.1.32`；bdinstall `j90.j`：`sdk_version: "4.3.2-rc.44.2-bugfix"`、
  `sdk_version_code: 403024451`、`sdk_target_version: 30`、`git_hash: "30e8a4b"`、
  `sdk_flavor: "cnInner"`、`not_request_sender: 1`；`assets/ss.properties`：
  `release_build: "efc910a_20261223"`；`sig_hash` =
  `md5(cert_der) = 56a962410c494bbaf0b58dba20cae56f`、`display_name:
  "红果免费短剧"`；无 `scene` 键。机型耦合字段取自指纹池
  （`fingerprint_for_cdid`）。身份字段：`cdid`/`clientudid`/`req_id` 各自
  UUIDv4；`openudid` 16 位随机 hex；`apk_first_install_time` 按 cdid
  确定性回拨 1~30 天。
- 出参：`{"server_time","device_id","install_id","new_user","device_id_str",
  "install_id_str","device_token","klink_egdi"}` + Set-Cookie `install_id` / `ttreq`。
  官方 7.4.9.32 的回执解析读取 `device_id_str` 和 `install_id_str`。番果用这两个字段激活档案，要求它们为非零十进制 ID。
  `klink_egdi` 随当前档案存储，由同一身份的业务请求使用。
  `device_id: 0` = 被静默拒（格式或指纹有变）。

**官方设备身份的确定性**：cdid/openudid 由 ANDROID_ID 等设备种子派生
（pm clear 后不变）；服务端对同一指纹恒回同一 install_id——「清数据
不掉身份」的根因。

## 来源与总述
来源：官方 Android App（com.phoenix.read）mitmproxy 抓包实测。业务端点
在 `api5-normal-lq.fqnovel.com`（下称 **lq 域**），签名五件套
（x-gorgon/x-argus/x-ladon/x-helios/x-medusa）+ `x-reading-request: {ticket_ms}-{random}` 头。
响应普遍为 **brotli 压缩 JSON**（请求头带 `accept-encoding: gzip, deflate, br`）。
业务参数一律放 **URL query**（POST 也是），POST body 另有 JSON 业务体。

公共 query 参数（每个请求都带，签名覆盖）：`device_platform=android, aid,
version_code, manifest_version_code, app_name, channel, device_type,
device_id/iid/openudid/cdid, os=android, os_version, dpi=460, resolution,
host_abi=arm64-v8a, _rticket={ms}, …`（即设备档案全量字段 + 时间戳，
见 `hongguo-signer::device::DeviceProfile`）。

**请求形态两族**（对齐时别混）：

|           | lq 域 reading 系                                    | sinfonlineb 域（landpage）                 |
| --------- | --------------------------------------------------- | ------------------------------------------ |
| 端点      | 榜单/新剧/日历/预约列表/搜索/弹幕/预约操作          | landpage（取流见下节，不走这一列）         |
| 头        | x-ss-dp + lc + x-reading-request（无五件套）        | 全签名五件套                               |
| POST body | **一律 gzip**（`Content-Encoding: gzip`）           | 未压缩（服务端两种都收）                   |

**参数必须逐值对齐抓包，不能凭「也能用」保留旧值**：`send_code` 的
`type=1` 能发码但被服务端按「换绑」场景处理（目标号已绑定其它账号时
报 1001），短信登录发码场景是 `type=3731`。

**桌面取流端点**统一使用当前设备的 MetaSec v5 会话和 Cronet 六头。固定许可与原生材料由仓库版本资源提供，构建时本地校验并随应用携带；构建与播放均不下载 APK，设备会话仍独立交换与持久化。

```
POST https://api5-normal-sinfonlinea.fqnovel.com/novel/player/video_model/v1/
POST https://api5-normal-sinfonlinea.fqnovel.com/novel/player/multi_video_model/preload/v1
POST https://api5-normal-sinfonlinea.fqnovel.com/novel/player/multi_video_model/player/v1
POST https://api5-normal-sinfonlinea.fqnovel.com/novel/player/multi_video_model/v1/
```

- 官方 7.4.9.32 静态分析显示，首页候选预取用 `OUT_FEED`（`preload`）。开启首页下一集预取配置时，该路径也能在临近片尾时预取同剧下一集。独立播放器的 `INNER_FEED` 候选用 `player`。主动点播可按配置等待进行中的预取，需要发请求时可走单集接口。
- 番果主动点播先复用缓存。`recent_read_video_opt_v653` 启用等待时，在允许的入口按 `wait_model_time` 等待同一 VID 的在途预取，超时或仍缺模型时发单集取流。批量接口用于后台预取，场景由首页或独立播放器决定。首页同剧下一集由 `video_feed_preload_next_episode_v699` 控制，进入配置的片尾窗口才预取紧接的一集模型。自动切集和预加载媒体层仍按界面状态决定。
- 签名头为 `x-khronos`、`x-ladon`、`x-argus`、`x-gorgon`、`x-helios`、`x-medusa`。签名使用最终 URL 和 gzip 后的 body。带 `x-ss-stub`、`x-ss-dp`、`lc`、`x-tt-store-region`、`x-tt-store-region-src`、`Content-Encoding: gzip` 与档案 cookie。实抓 query 将 `_rticket` 放在第 4 项。
- **新匿名会话的播放 flags**：`x-medusa` 字段 10 与 `x-gorgon` 第 4–5 字节必须为全零；字段 21 为 `369`。旧 `0x0504` flags 只兼容部分历史会话，对新注册设备会得到 HTTP 200 / 0 字节。SDI 会话交换使用独立的 `SDI_FLAGS=2`，不能与播放 flags 混用。2026-12-16 用全新注册的 7.4.9.32 设备验证：修正 flags 后批量预取返回 25–27 KB 真实模型，并完成 720P 渐进流填充与首帧呈现。
- `video_player_api_dr_scene` 选择带场景路由或无场景路由。`multi_video_model_opt_v668` 独立控制 ID 格式。两项均优先读取 AB，再读取普通设置，默认关闭。分组开启时批量按条目类型写入 `mixed_video_id_map`。分组关闭时仅无场景路由带逗号分隔的 `video_id`，有场景路由省略 ID 字段。批量 `video_platform=1024`。
- 分集档案使用同一个场景开关。开启时路径段与 `dr_scene` 同值：预取与详情页走 `/novel/player/multi_video_detail/preload/v1` 发 `dr_scene=preload`，播放器内补拉走 `/novel/player/multi_video_detail/player/v1` 发 `dr_scene=player`（官方 `TrailerDataCenter` 实值）；关闭时走 `/novel/player/multi_video_detail/v1/` 并省略该字段。`digg_interface_opt_703` 控制批量详情的 `disable_digg_stat`，`short_video_relate_book_migrate_to_expand_data_v717` 控制批量详情及详情页元信息的 `disable_video_relate_book`。两个布尔字段默认 `false`。
- 搜索结果打开时，单剧详情请求发送 `source=4`、`caller_scene=search` 和 `detail_page_version=0`，并从同一响应读取页头及当前剧的有效分集。单剧详情失败或缺少有效分集时，分集档案才以 `source=7` 和 `caller_scene=search` 补拉。可取得窗口尺寸时，两条请求使用窗口的实际像素宽度，并随 `screen_width_px` 一起发送缩略规格。详情标记 `disable_play=true` 的分集不参与在线取流或模型预取。
- 单集始终带 `video_id`、`biz_param`。分组开启时带顶层 `content_type`，关闭时普通分集用 `biz_param.video_id_type=0`。独立播放器用选中分集档案里的 `content_type` 和 `video_platform`，缺省分别为 `1` 和 `3`。首页主动请求的 `source=9`，普通独立播放器 `source=4`。显式重拉启用 `use_os_player`。同一 VID 的主动请求有序执行。
- 清晰度和 MP4 对齐开关读取 `series_resolution_v635`，默认分别为 `true` 和 `false`。模型有效期读取同一响应节点的 `expire_time`。番果优先用同源 HTTPS 响应的 `Date` 和本机单调时钟计算远端经过时间，缺少有效 `Date` 时使用本机时间。缺少有效截止时间时沿用 600 秒缓存。
- `video_ip_direct_v699` 启用冷启动阶段且处于 `cold_stage_time` 窗口时，单集和批量请求发送 `use_server_dns=true` 及 `use_server_dns_scene=cold_start_stage`。窗口单位为毫秒，`0` 表示无限定窗口。
- `data.{vid}.video_model` 是 JSON 字符串。批量只缓存响应中按请求 VID 精确返回的条目，单集也支持 `data.video_model`。模型缓存重置会丢弃此前已发出的请求结果。流表支持数组和旧的 `video_1` 至 `video_8` 对象。单集 HTTP 200 空体时，普通播放可复用同一缓存代次内已经到达且仍有效的同 VID 预取模型。缓存未命中或强制刷新时归 `EmptyResponse`。非空响应里无可用流及 base 族非零错误归 `StreamMiss`。reading 系小写 `code` 走 `check_code`。
- 原档案验证、配置方式与历史端点证据见 [REQ-HG-003 播放对齐交接](./req-hg-003-playback-parity.md)。

### 预取动态配置

- `GET https://abtest3-misc-lq.zijieapi.com/common` 带 `cj_pay_sdk_version=8.1.7`、`ecomterm_sdk_version=44900`、`account_region=cn-gd`。`code=0` 时读取 `data.<配置名>.val`，包括 `peak_time_v629` 和 `peak_time_video_preload_opt_v605`。
- `POST https://is-lq.snssdk.com/service/settings/v3/` 使用 `Content-Type: application/json` 和单字节请求体 `0x00`。实抓业务参数含 `app=1`、`settings_time`、`font_scale=100`、WiFi 的 `network_type=4`、`account_region=cn-gd`。响应的 `data.settings_time` 供下次增量刷新，`data.settings.video_preload_prepare_v619` 提供候选数、字节预算和压制档。压制档每项采用 `集数x字节数`。
- 官方先读 AB 实验，再读普通设置，最后用内置默认值。原档案的实读结果见 [播放对齐交接](./req-hg-003-playback-parity.md#首页预取与媒体磁盘缓存)。

## 1. 排行榜（内容 tab × 子榜 × 筛选面板 × 月榜）
```
GET /reading/bookapi/bookmall/cell/change/v        # 注意 /v 不带斜杠
```

固定参数：`cell_id=7470092475068071998, tab_type=26, selected_items=all,
category_id=0, cell_sub_id=0, client_req_type=2, client_template=2, gender=2,
limit=0, offset=0`（其余定位参数见下）

**翻页协议**：

- 每页 **10 条**，响应 `next_offset` 步进 10（首屏响应可交付
  11 条——`next_offset` 仍是 10）
- **首屏**（换 tab/子榜/筛选/月榜后的第一批）：`offset=0`、
  **`unlimited_selector_change_type=2`**、不带 `session_id`、不带
  `filter_ids`
- **翻页续载**：`offset=next_offset`、**`usct=1`**、回传响应下发的
  `session_id` + `filter_ids`（本会话已下发的 series_id 逗号表，官方带
  尾逗号）+ `rank_version`（见下）。**续载带 usct=2 会被服务端当「换一批」
  处理——滚动加载重复/错乱的根因**
- ⚠️ **`filter_ids` 是全局排异**：带满 fid 的旧
  窗口重放，服务端不是重发原窗口，而是**跳过全部已见、从未见段接着发**
  （滚 3 页后重放 offset=10 → 回第 32~41 位）。因此该协议只能顺序增量，
  **任何带旧游标的全页重放都会跳档**（前端 staleTime=0 重挂载重拉正是
  这个形态）。项目的对策：`rank_list` 后端持有
  会话累积账本，对外**窗口语义**——同 (session, offset) 重放恒得同批
  条目（幂等），账本不够深才向上游顺序补页；`recommend_info.rank` 是
  页内位次（可重复缺号），连续名次由客户端按拼接序号自算
- `rank_version`：响应随行下发（data 与 cell_view 两层同值，JSON 数字），
  客户端全局记最新值、后续请求原样回传（字符串形态）

**月榜（榜单历史）**：月榜型子榜（必看/收藏/
臻果…）的选项表在响应 `cell_selector.outer_row.items[].sub_cell_selector.
outer_row.items[].background_selector.inner_rows[]`，与 panel_selector
同构：综合行 `date_all`（总榜）+ 年份行 `date_YYYYMM`（2026年 10月…
2025年 …）。选中值经 **`background_selected_items=date_YYYYMM`** 回传
（2026年9月 = `date_202609`），与 `panel_selected_items` 相互独立、可
同时携带；默认（当前月）可不传。

### 1.0 首页推荐流
信息流首页的**两段式**数据源（本仓 `fetch_recommend_feed` 同构）：

**首页（切 tab）**：`GET /reading/bookapi/bookmall/tab/v?client_req_type=4&tab_type=<T>`
（query 另带 bottom_tab_type=7/tab_index=0/screen_width_px=1078/stream_count 等 18 项
业务参数——与官方 cr=4 样本逐字段一致，其余设备参数由设备档案注入）

- ⚠️ **官方手机 App 的形态分场景**：
  启动首拉顶栏 `tab_type=16&client_req_type=1028`（响应只有 4 条 tab_item，
  **不带 feed**，首屏列表走本地缓存）；`tab_type=-1&client_req_type=3` 是
  按 bottom_tab 域取全部 tab 的通用查询；**切频道才发 `cr=4&tab_type=<T>`**
  （响应 tab_item 自带该频道 feed，本仓两段式即此形态）；信息流刷新走
  `cell/change?client_req_type=2`。注意点频道 tab 会自动续播上次看的剧
  （直接进沉浸页），抓不到 cr=4 不代表它没发
- tab 表：**关注 45 / 漫剧 36 / 真人剧 39 / 推荐 16**，`tab_item[T]` 自带
  `bookstore_id`（=cell/change 的 plan_id，**每 tab 不同**）+ 会话 `session_id`
- **7.5.1.32 顶栏实测**：客户端身份 `75132/7.5.1.32`（`REGISTER_REGIME=75132:4.3.2-rc.44.2-bugfix`）下，
  `fetch_feed_tabs` 的 `tab_item[]` 返回 **45:关注 | 105:年度大赏 | 36:漫剧 | 39:真人剧 | 16:推荐**；
  壳只按返回顺序与标题渲染，不为任何 tab 合成/补位。`105`（年度大赏）按产品决定从顶栏过滤不显示，不提供入口和页面，不向 Feed 接口请求 `channel=105`；未知 tab_type 不伪造请求。`45` 关注是否下发
  由服务端/身份决定（实测某次游客启动 API 只返回 `105/36/39/16` 四项），壳不得自行补回。
- **关注 45**：登录后用 `show_type=648 (HgFollowContentCell)` 定位作品流，不能拿
  `647 (HgRecommendPeopleCard)` 翻页。作品直接是子 cell 的 `video_detail`，而不是
  `video_data[]`。作品身份和起播取 `video_detail.video_list[0].series_id / vid`；
  `related_album_id` 是底栏关联剧，不应当作作品播放目标。续页同样按关注 cell 解码。
  PUGC 卡片按作品单独播放，展示 `ugc_user_info` 的创作者和 `bottom_bar.text`；
  「观看关联短剧」进入关联剧播放器，走关联剧自己的档案和续播记录，不复用高光的 vid 或集号。
  当 `bottom_bar.bottom_bar_type=album` 时，该 ID 指向创作者合集而非短剧。
  合集播放器用 JSON `POST /novel/player/album_detail/v1/`（`album_id`、
  `need_video_detail_info=true`、`biz_param.source=4`）；作品顺序取
  `data.album_data.video_detail_list`，用 `data.video_detail_data` 补充缺失详情。
  从作品打开合集时先对视频 VID，再对合集成员 ID，最后用唯一匹配的服务端集号定位；
  找不到对应集时提示重试，不默认播开头。作品字幕保留真实集数，不加「高光」角标。
- **选择服务端推荐 cell**：优先 `show_type=407`（cell_name=「猜你喜欢」），
  而不是第一个运营卡（例如 `show_type=583`）。旧版响应缺少类型时，才从嵌套
  `cell_data[].video_data[]` 找有影片条目的 cell；不把任意运营卡作为空批的续页定位。
- **推荐流和顶栏的分页独立**：外层 tab 的 `has_more=false` 不是短剧推荐流的结束标记。
  使用有效的推荐 cell、计划和会话启动续页；优先使用推荐 cell 的会话、偏移和显式
  `has_more`，随后以 `cell/change` 的返回为准。续页未返回新会话时沿用本次会话。
- NSH 只按服务端返回的剧集顺序展示，不在流尾拼接观看历史或收藏。历史仍用于命中同一剧时续播。
- 用推荐的 id 打 tab39 服务端回落混合池（全 1004 漫剧）——「真人 tab 全是
  漫剧」的根因；取错 cell 则翻页恒空——「漫剧 tab 空批」的根因

**翻页**：`GET /reading/bookapi/bookmall/cell/change/v`（cell_id + plan_id 用
目标 tab 自己的）+ 三件套：`session_id`（首页下发）+ `offset`（**上一页响应
的 next_offset**，例如 0→6→12）+ `filter_ids`（已下发过的 series_id 逗号表）。
个别响应仍会重复，NSH 合并时保留已加载的顺序并按 ID 去重。

- 响应 `data`：`cell_view.cell_data[].video_data[]`（条目身份在
  `video_detail`：series_title/series_cover(_uri)/series_id_str/episode_cnt/
  series_play_cnt/content_type/category_schema）+ has_more/next_offset/session_id
- **展示字段**：
  - 热度行（火焰图标+文案）= 条目级 `rec_tags[]` 的 `data_type=1` content
    （「共217万人在追」「真人剧新番榜 No.4」「4920万热度」，多段拼接）
  - 运营角标 pill = `video_detail.tag_info.text`（「新剧」，官方随 bg_color）
  - `secondary_infos`：data_type 缺省/0=季徽（「第1季」）、3=题材、4=评分
    （「9.6分」）
- 内容按时间桶在服务端轮换，「换一批」= 新会话重拉（filter_ids 清空）
- 我们的落点：`recommend/mod.rs`（`fetch_recommend_feed`）（两段式 +
  配置进程缓存 + 抓包已知值兜底）+ `discover_cmd` + `useFeed` 三件套翻页
- ⚠️ **翻页必须带 `filter_ids`**：翻页请求 `offset=0` + session +
  filter_ids=已刷过的 series_id，服务端不做会话内去重，漏传会重复刷
  已看过的剧
- **取流选路**见「取流端点」节。模型暂存有效期为 10 分钟，首页候选固定使用 `preload/v1`。
  `mixed_video_id_map` 按**条目 content_type 原样串**分组（key 错配 →
  不发货；漫剧 feed ct=1004→"1004"、真人剧 ct=1→"1"、书城 cell 条目
  1001→"1001"）。未注册 content_type 不猜 key。
- 档案预取（非流表）：`multi_video_detail/preload` 的 `series_id` 是
  **逗号串**（6 部一发），响应 `data[series_id]` 按剧分发。
- `content_type` = **这一集所属剧的真实类型，随剧变**（官方样本
  1004/1/1001 各配其剧，不是协议常量）。
- 单集链路（`fetch_play_url`）先检查模型暂存，再请求 `video_model/v1/`。vid→content_type 注册来源：
  推荐流解析（入口 vid）、分集档案解析（整剧各集，`video_data.content_type`）、
  批量分组、壳起播（整剧注册）。未注册报 `ContentTypeUnknown`，不填占位。
- ⚠️ **不要用 landpage（找页筛选端点）当首页推荐**：匿名设备永远回
  同一批静态默认列表，且翻页不回传 session 换源重复——首页推荐必须走
  本节 bookmall 端点。

### 1.1 内容 tab 与子榜
顶部内容 tab 用 `selected_items` 切换，子榜用 `sub_selected_items`，
两者成对出现：

| 内容 tab | selected_items       | 子榜 sub_selected_items（部分）                                                                                   |
| -------- | -------------------- | ----------------------------------------------------------------------------------------------------------------- |
| 全部     | `all`                | `ranklist_hot_sc` 等 8 个（下表）                                                                                 |
| 真人剧   | `human`              | `human_hot_sc` / `human_hot_play` / `human_new_rank` / `human_hot_search` / `human_must_watch` / `human_followed` |
| 漫剧     | `comic_series_rank`  | `comic_series_hot_rank` / `comic_series_hot_play` / `comic_series_new_rank` / `comic_series_hot_search`           |
| AI剧     | `ai_playlet`         | `ai_playlet_hot_sc` 等 6 个                                                                                       |
| 演员     | `ranklist_celebrity` | 无子榜；**响应 video_data=0**（条目是演员形态），客户端剧集 UI 跳过                                               |
| 系列剧   | `series_album`       | `series_album_hot_sc` / `series_album_new_rank`（新季榜）                                                         |

「全部」tab 的 8 个子榜：

| 榜单   | sub_selected_items       |
| ------ | ------------------------ |
| 推荐榜 | `ranklist_hot_sc`        |
| 热播榜 | `ranklist_hot_play_sc`   |
| 臻果榜 | `ranklist_prestige`      |
| 预约榜 | `ranklist_subscribe`     |
| 新剧榜 | `ranklist_new_rank_sc`   |
| 热搜榜 | `ranklist_hot_search_sc` |
| 必看榜 | `ranklist_must_watch`    |
| 收藏榜 | `ranklist_followed`      |

### 1.2 筛选面板（panel_selected_items）
面板选中项用 `panel_selected_items` 传值，**单值**——
每次点击整组替换（女频→点古装后只剩 `cate_308`，不带 `gender_female`）：

- 行「综合」：总榜（不传参）/ `gender_female` 女频 / `gender_male` 男频
- 行「时代背景 / 主题情节 / 角色设定」：`cate_*`（古装=cate_308、
  逆袭=cate_739、萌宝=cate_28…）
- 漫剧子榜多一行「画风」：`style_*`（3d=style_1685…）

**选项表由响应随行下发**：`data.cell_view.cell_selector.outer_row.items[]`
（内容 tab）→ `sub_cell_selector.outer_row.items[]`（子榜）→
`panel_selector.inner_rows[]`（筛选行，`row_name` 行名、`selection_type=1`
单选、`items[].selector_item_id`，空 id = 总榜）。完整样本
`captures/rank-selector-schema.json`。我们的实现（`rank.rs
parse_cell_selector`）原样展开给前端渲染，不在前端硬编码选项。

响应：`data.cell_view.cell_data[]`（每块=1 条，`cell_name="小卡"`、`show_type=505`），
条目在 `video_data[]`：

- `title` 书名、`series_id`、`vid`、`cover`（HEIC，需转官网 webp 方案）
- `sub_title`（"玄幻·全200集"）、`sub_title_list[]`（分类标签）
- `score`（"8.0"）、`play_cnt`、`episode_cnt`、`duration`
- `rec_text_item.RecommendText`（"13707万最高热度"）
- `secondary_info_list[]`（"258.7万收藏"）
- `recommend_info`（JSON 字符串，含 `rank` 排名）
- `video_desc` 简介、`category_schema` 分类 schema JSON

## 2. 新剧推荐
```
GET /reading/bookapi/bookmall/cell/change/v1/      # 注意 v1/ 带斜杠，与排行榜不同
```

参数：`cell_id=7431550523368554558, selected_items=firstonlinetime_new,
cell_gender=2(全部)|1|0, change_type=1, client_req_type=1, limit=18, offset=0`

响应结构与排行榜相同（cell_data[].video_data[]）。

## 3. 上新日历（新剧页第二 tab）
```
GET /reading/user/subscribe/list/v1/
```

参数：`active_panel=6, gender_type=2, need_calendar_schema=true, tab_style=2, tab_type=5`

**切日期：`target_date=YYYYMMDD`**（`date` 等其它候选参数名全部无效）。
传它服务端只回该日条目，另附
`calendar_loc_info{start_pos,end_pos,down_has_more,up_has_more}`。

响应条目有**两种 schema**，服务端按请求形态分发：

| 形态 | 触发条件                            | 条目结构                                                                                                                                                                            |
| ---- | ----------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 嵌套 | 匿名请求（无 install_id Cookie）    | `subscribe_data.{series_id,title,vid,score,...}` + 顶层 `category/rec_tags/schedule_publish_time/is_online`                                                                         |
| 扁平 | 带 install_id Cookie 或 target_date | 字段直接在条目上：`item_id,name,cover,item_desc,sub_title_list[],category,categories,schedule_publish_time,expected_publish_time,is_online`；**无 vid**（点击走 seriesId 解析详情） |

首页（不带 target_date）返回默认日（今天）条目 + `calendar_schema.date_list`
（前后各一周）+ `default_date`；条目跨日分布时 `has_more/next_offset` 翻页。

新日历先独立拉面板：`tab_type=5, version=0, req_type=panel_only,
need_calendar_schema=true, offset=0, session_id=`。读取
`data.calendar_schema` 及根层 `SelectorRows`（小写别名 `selector_rows`）
的首行：`type, row_name, items[].{show_name, selector_item_id}`。
同日列表请求不带 `req_type`，用 `target_date, need_calendar_schema=false`；
全部不传选择，真人剧/漫剧用服务端下发的选择编码到 `select_items`
JSON 字符串，比如 `{"genre":["comic_series"]}`。切类重置分页；
续页分别使用响应的 `next_offset`、`calendar_loc_info.subscribe_offset`
及 `session_id`，不把两个 offset 当成同一个值。

必须由服务端按选择取数据。官方 APK 7.4.3.32 游客切到「漫剧」有独立内容，
桌面仅筛「全部」会漏剧。协议来自官方游客页面公开 Lynx 模板，并用 Mac
游客会话复核了日历面板的 `shortplay`、`comic_series`。旧服务缺少面板时
仍走原未筛选日历，不猜测剧集形式。

### 新剧预约（发现）

与上新日历同一列表端点，`tab_type=2, version=1, limit=10`，首页
`offset=0, session_id=`。先发 `req_type=panel_only` 读取根层三组
服务端选项：`genre`（体裁）、`gender`（受众）、`sort`（排序）。
按选择发 `select_items` JSON；有任一具体选择时，其余未选组保留空数组。
读取列表时不传 `req_type`，分页续传响应的 `next_offset/session_id`。
游客响应已核对体裁、受众、排序及卡片的 `expected_rec_text` 等字段。
单剧预约动作复用现有账号接口，不是个人「我的预约」的 `tab_type=13` 列表。

## 4. 找剧（筛选浏览）
```
POST /reading/distribution/category/landpage/v1/   # 与首页推荐同端点，JSON body
```

```json
{
  "client_req_type": 3,
  "filter_ids": "",
  "limit": 18,
  "need_selector_panel": false,
  "offset": 0,
  "req_scene": "default",
  "req_type": "only_content",
  "select_items": {
    "category_dim_epoch": [],
    "category_dim_role": [],
    "category_dim_theme": [],
    "gender": [],
    "genre": [],
    "online_time": [],
    "sort": []
  },
  "session_id": "20261003165900B053FA3876D73D9E20A0"
}
```

**翻页形态**：首页 `offset=0, session_id=""`，
响应下发 `session_id` + `next_offset`；第 2 页起 `offset=next_offset 游标递增`
且 **`session_id` 必须同值回传**（服务端按它记住筛选上下文）——用算术 offset +
空 session_id 翻页会让结果集换源（条数与官方 App 对不上的根因）。
`limit` 服务端按请求值发放（官方 18，我们用 20/页——20 条足额
返回且 next_offset 跟着走）。

筛选维度：`genre`(体裁) `category_dim_theme`(主题) `category_dim_role`(设定)
`category_dim_epoch`(背景) `sort`(推荐/最新上架/最高热度/最高收藏)
`gender`(受众 男频/女频) `online_time`(7/14/30/90 天内上新)。

**条目标记字段（`video_data[]` 内）**：`sub_title_list[]`
的 `data_type` 语义：**0=季文本**（「第1季」）、**3=分类**（「古装」，与
category_schema 重复）、**27=热度文本**（「1705万」，官方配火焰图标
`rec_icon_url`）——官方 App 剧名上方热度行/季角标同源。
**`tag_info`（对象）是官方运营角标**：`{text:"红果首发/新剧/爆剧…",
icon_url, enable, position}`（剧名前标签）；同名容器在 plan/v 里装的是
「第N季/同IP」。`recommend_info`（JSON 串）含 `rank`（当前列表位次）。

## 5. 搜索
```
GET /reading/bookapi/search/tab/v
```

参数：`query=丧尸, tab_type=11, count=100, offset=0, use_correct=true,
bookshelf_search_plan=4, need_personal_recommend=1`

翻页：`offset=N&passback=N&search_id={首响应返回的 search_id}`（综合 tab
首页只回 4~6 条，next_offset 顺延，第二页起 ~100 条/页）

**风控要求**：必须带有效 `install_id`（query 的 `iid` 与
Cookie 的 `install_id` 一致 + `ttreq` 票）。失效 id 的表现是 **HTTP 200 + 0 字节**
静默拒，且会连坐其他 reading 接口。请求头无 x-gorgon/x-argus/x-ladon
（reading 轻签名：`x-ss-dp + x-reading-request + lc` 即可，多带也能过）。

响应：`search_tabs[]`（tab_type: 综合=11 / 剧集=29 / 视频=30 / 讨论=31 /
小说=1 / 用户=27 / 听书=2）。综合 tab 的 `data[]` 每条含 `video_data[]` 剧集数据，
`has_more`/`next_offset` 控制翻页。

### 5.1 输入联想 `GET /reading/bookapi/search/suggest/v`
**查询词参数名是 `q`**（不是 search/tab 的 `query`），业务参数逐值对齐：
`q=女帝, bookshelf_search_plan=4, bookstore_tab=16, count=0,
need_personal_recommend=1, need_preload=true, search_source=1, tab_name=feed`。
reading 轻签名 + 匿名 cookie 可用。

响应 `data.query_result_v2[]` 每条：

- `name`（=剧名联想词）、`keyword`（=series_id）、`sug_abstract`
  （「第1季·玄幻·4105万热度」摘要行）
- `search_high_light.rich_text`：`<em>关键词</em>` 高亮形态
- `video_data{series_id, vid, cover(HEIC), title, video_desc}`——带它的条目
  可点击直拨播放；缺它的纯词条目只能回填搜索
- 旧版 `query_result`（纯词数组）与 `suggest_result`（null）同时下发，不用

## 6. 我的预约
```
GET /reading/user/subscribe/list/v1/
```

参数：`is_online=true(已上线)|false(待上线), limit=20, offset=0,
subscribe_offset=0, subscribe_order_type=0, swipe_type=0, tab_type=13`

登录后条目为扁平形态（`item_id/name/has_subscribed/schedule_publish_time/...`），
`data.online_total_count` / `offline_total_count` 是两栏计数。

## 7. 预约 / 取消预约
```
POST /reading/bookapi/search/uncover_subscribe/v
```

- **body 是 gzip 压缩的 JSON**（头带 `Content-Encoding: gzip`）：
  `{"item_id": <series_id>, "item_type": 1, "op_type": 1 预约 / 2 取消,
"shark_param": {埋点上下文，不校验}, "wish_list_all_del": 0}`
- query 只放设备指纹；reading 轻签名头（x-ss-dp/lc/x-reading-request）；
  **必须带登录 cookie**，响应 `code==0` 即成功
  （操作完记得还原用户的原代理）
- 响应可带 `subscribe_series_album_detail`（对象 map，键为请求的 `item_id` 十进制字符串），
  条目为 `{"RelatedAlbumID": "<系列剧集 ID 字符串>", "SeasonIndex": <整数季号>}`。
  `SeasonIndex <= 0` 视为未知季号；`RelatedAlbumID` 缺失/空白不弹整季确认。
  单季预约响应命中条目且 `RelatedAlbumID` 非空白时，官方弹「本季预约成功，为你预约该系列全部季？」确认。
- 用户确认整季后对**同一端点**再发一次请求：body 形状同上，
  `{"item_id": <RelatedAlbumID 正整数>, "item_type": 18, "op_type": 1,
  "shark_param": 同上, "wish_list_all_del": 0}`；该次请求不再触发二次确认。
  `RelatedAlbumID` 非正整数属于脏数据：本端直接拒绝，不发 `item_id=0` 的兜底请求。
- 取消预约只对当季发 `item_type=1, op_type=2`（不调 `item_type=18`）；取消响应仍带
  `subscribe_series_album_detail[item_id]` 条目时，官方据此提示系列预约已取消。
- 整季确认流程依据官方 APP 7.4.9.32 静态反编译（`SearchUncoverSubscribeResponse` /
  `SubscribeSeriesAlbumDetail` / `subscribe/d.java` 确认回调），非抓包实测。
- 「我的 → 预约」的行内取消沿用单条接口。「管理 → 删除选中」按 Android APK 的 `MineReservationViewModel.deleteSelected` 走 `POST /reading/user/subscribe/delete/v`。请求 `{"item_id":["<预约条目 ID>"],"not_del_item_id":[],"all_select":false,"is_online":<当前页签>,"tab_type":13}`。两个 ID 数组均为字符串（`DelUserSubscribeItemRequest`），不能转换成 JSON 数字。只删除显式选中的条目，不使用服务端全选。
- 批量取消的 ID 取列表每行外层的 `item_id`，不是已上线条目的 `subscribe_data.series_id`。写入响应 `code=0` 只表明请求已受理；「我的预约」从两个页签分别用新会话拉全并复核，只有原记录和剧集都不再出现才算已取消。分页不完整时不报成功。

## 8. 短信登录（passport 系）
```
POST /passport/mobile/send_code/v1/   mobile 密文 + type
POST /passport/mobile/sms_login/      mobile/code 密文 + csrf cookie
POST /passport/upsms/verify/          MFA 上行短信轮询（form body）
```

> 扫码登录不可用：抖音开放平台 10015（client_key 不放行 web 扫码）+
> passport 16（aid=8662 无 web 扫码权限）——服务端权限墙，仅短信登录
> （含 MFA 上行短信）可走。

- `mobile` / `code` 都是 **XOR(0x05) hex 密文**；mobile 密文须带
  **`+86` 国码前缀**（不带按残缺号处理）；`mix_mode=1`
- 发码响应 **Set-Cookie `passport_csrf_token`** = 会话绑定凭据，
  sms_login 的 cookie 带上它（body **不传** mobile_ticket）
- `type`：发码场景参数，1 与 3731 都受理
- 登录成功 Set-Cookie 下发会话全家桶：`sessionid`/`sid_tt`/`sid_guard`
  （60 天）/`uid_tt`/`odin_tt`/`d_ticket`/`passport_mfa_token` 等
- 参数放 query 还是 body form-urlencoded 均可（服务端都解析）；
  发码对格式合法的号不做真实性校验（179 虚构号也发码成功）
- 错码响应 `error_code=1202`（"验证码错误"，data.description 带文案）

**MFA 上行短信流程**（换设备/风险登录触发，error_code=2046）：

1. sms_login 返回 `data.biz_params.{passport_mfa_retry_tag, sms_code_key}`
   - `encrypt_uid` + `event_params{log_id,verify_reason,verify_scene}` +
     `common_params{copywriting_key,ies_safety_diversion_tag}` +
     `verify_ways[]`（`mobile_up_sms_verify` 项含 `channel_mobile` 通道号与
     `sms_content` 回复内容，如 回复 "YZ"）
     **通道号陷阱**：API 下发 `channel_mobile=9515211003`
     （宁夏银川 95 扩展号段）——**回复到它服务端收不到**，真实可回复
     通道是 `10691859839103`（运营商 106 网关，客户端内置号码）。
     我们已在 `login.rs real_upsms_channel` 做同款替换，未知号码透传
     （换号需重新抓包确认）。
2. 轮询 `POST /passport/upsms/verify/`：body 为 form（`biz_params` 是
   JSON 串 + 上述上下文字段 + 常量 `new_authn_sdk_version=1.1.31`、
   `request_tag_from=h5`，另有两个空值字段 `new_verify_flow=`、
   `verify_ticket=`）；`error_code=1045` = 等待用户回复短信。
   **MFA 会话绑定**：触发 MFA 的 sms_login 响应
   会 Set-Cookie `passport_mfa_token=<短token>`——轮询请求的 Cookie
   **必须带它**，缺了服务端永远回 1045（回复短信也没用）
3. 用户回复短信后轮询返回 `data.registered=true`（附 ticket，可忽略），
   **该响应再 Set-Cookie 一个新的长 `passport_mfa_token`**——重登请求
   必须带这个新值。**此时还没有会话**——再发一次 sms_login（原 code
   密文 + `passport_mfa_retry_tag` 明文 + `sms_code_key` **密文**）成功
   拿 cookie
4. 退出登录**无网络请求**（纯本地清账号）

## 会话有效期与 x-tt-token
- **sessionid 有效期 60 天**：`sid_guard = <sessionid>|<登录时间戳>|5184000|<Expires>`
  （5184000s = 60 天）。手机"登录一次在线很久"的直接原因。
- **续约**：客户端侧无任何 refresh/auth 端点（passport 路径只有
  send_code/sms_login/upsms）——token 里的 refresh 段不被主动使用，
  最可能是服务端对活跃用户在响应头滑动续期（未实证，可在 addon
  记录响应头验证）。过期后重新短信登录。
- **x-tt-token 双 token**：登录**响应头**下发 `00<access 195位>--<refresh
150位>-3.0.3`（Set-Cookie / body 里都没有）；请求带**前 56 位短形式**
  （`00`+sessionid+22 位），官方 App 每个请求都在场。我们已对齐：
  `AccountState.token` 落库 → `ApiEnv.x_tt_token` → `send_once` 注入头。
  旧账号该字段为空（不带），下次登录自动补上。
- 登录态完整凭据：sessionid / sid_tt / sessionid_ss（同值）+ sid_guard +
  uid_tt(_ss) + odin_tt + d_ticket + n_mh + session_tlb_tag 等 17 个 cookie
  （`extract_cookie_pairs` 全收，同名后值覆盖）+ x-tt-token 头凭据。

## 用户资料
```
GET /reading/user/info/v1/    ← lq 域（api5-normal-lq.fqnovel.com）+ 轻签名头 + 登录 cookie
```

- **host 陷阱**：这接口虽属 passport 语义，但挂在 reading 族统一的
  `api5-normal-lq.fqnovel.com`（`LQ_API_ORIGIN` + `api_call_reading`）。
  挂 novel.snssdk.com 上是 404。
- 响应 `data` 顶层含 `avatar_url` / `bg_img_url` / `name` / `screen_name`
  / `sec_user_id` 等；`user_info()` 已解析 avatar_url → `AccountState`。
- 另一来源：**sms_login 成功响应的 `data` 顶层同样带 `avatar_url`**，
  登录时直接入库，无需二次请求。
- 会话自检：`cargo test --lib probe_user_info_with_cookies -- --ignored
--nocapture`（`HG_LOGIN_COOKIES="k=v; ..."`），不发短信只读。
- 头像 CDN 是 `p3.douyinpic.com` / `p9-passport.byteacctimg.com`，前端
  CSP `img-src` 已含 `https:`，`<img>` 直连可显。

## 找剧筛选面板
```
POST /reading/distribution/category/landpage/v1/   # 与推荐流同端点
{"need_selector_panel":false,"req_scene":"default","req_type":"only_panel"}
```

- 响应 `data.selector_rows[]`：`{type, row_name, items:[{selector_item_id, show_name}]}`
- 八行：`genre`(体裁 short_play/comic_series/ai_series) `category_dim_theme`(主题 29)
  `category_dim_role`(设定 42) `category_dim_epoch`(背景 11) `sort`(推荐
  online_time/hot_score/hot_collect) `gender`(受众 1男/0女) `online_time`(时间 days_7/14/30/90)
  `duration`(长度 duration_0_60/60_120/120_plus)
- ⚠️ **面板按设备下发不齐**：匿名/带 cookie 档案都回 8 行，
  app 设备档案只回 7 行（缺 duration）。但 `select_items.duration` 服务端
  必认（duration_0_60 过滤生效），前端缺行时合成兜底（选项 id 以抓包为准）
- 内容请求（找剧/推荐流同款）：`client_req_type:3 + req_type:"only_content" +
limit:18 + offset + select_items`（每维单元素数组，空选给 `[]`）；
  `session_id` 首页空串、翻页回传
- 响应压缩：landpage 系是 **brotli**（抓包 jsonl 里 resp_body 是
  b64(brotli(JSON))，addon.py 的 safe_text 会 b64 保真）

## 相关作品·系列
```
GET /reading/bookapi/plan/v?book_id=<series_id>&from=detail_page_more_related
    &scene=10&offset=0&limit=0&need_personal_recommend=1&bookstore_tab=0
    &bookstore_tab_type=0&current_chapter_num=0&total_chapter_num=0&post_id=0
    &is_horizontal_screen=false     ← reading 族轻签名头，lq 域
```

- **懒加载**：打开 series 页不请求，点「相关推荐」tab 才发
- 响应 `data[]` cell 列表：`cell_name:"相关作品"`（14 条：同系列各季
  `tag_info.text`=第1季/第2季… + 同 IP 作品）与 `"猜你喜欢"`（可为空）
- 每项：`series_id/title/cover(~tplv-shrink:640:0.image，扩展名假、内容
JPEG，前端直连 <img> 可显)/score(字符串"8.0")/play_cnt/episode_cnt
(0=未上线→「即将上线」)/video_desc/tag_info.text 角标`
- 未上线（即将上线）条目卡片带「预约」钮（预约接口已有）
- 我们的落点：`detail.rs fetch_related_series` + `related_series` 命令 +
  详情页「相关作品·系列」卡片行（`series-detail-page.tsx RelatedWorks`）

## 详情页头部数据面
三个数据源拼出与官方 App 一致的头部（评分行/热度/徽标/选集时长）：

- **评分 = 剧评接口（9.0 的 series 形态）`data.extra.credibility_score`
  （JSON 数字 8.3）+ `credibility_score_count`（1247）**——与官方 App 头部
  「8.3分 1247人评分」逐一吻合。⚠️ 同响应 `extra.book_info.score` **恒为
  空串**（勿用它取评分）；`book_info.tags` 是书
  维度标签，与详情头部徽标也不是一套
- **红果热度值 = `video_detail`（第 6 节同端点）的 `hot_score`**（37860097
  → 头部「红果热度值3786万」）；同响应 `video_list[].duration`（秒）是
  选集格「02:35」角标
- 头部徽标行构成：季徽（secondary_infos data_type=0，高亮）+「全 N 集」
  （episode_cnt，前端合成）+ 题材（data_type=3）
- 数字格式化口径（对齐官方 App）：万/亿一位小数、整数省小数点
  （27.05万→27.1万、3786.01万→3786万；`formatCountPrecise`）
- **出品方 / 演职员 = `video_detail` 的 `data.video_data.main_creator_users[]`**
  （`base_info.{user_id,user_name,user_avatar}` + `user_tag.sub_title_list[0].text`
  出角色文案；⚠️ 匿名设备**该字段不返回**，登录态才有）。

  ⚠️ **`user_avatar` 是「签名 http」地址**：
  `http://p3-reading-sign.fqnovelpic.com/novel-pic/<hash>~tplv-s85hriknmn-jpeg-v1:144:0.jpeg?lk3s=...&x-expires=...&x-signature=...`
  ——服务端 http/https 都回 200（同一签名），但**浏览器侧 http 会被 CSP
  `img-src`（无 `http:`）与混合内容拦掉** → `<img>` 空白。所以 Tauri 壳这处
  必须过 `normalizeAvatarUrl`（http→https；见 `src/utils/image-url.ts`），
  与评论/弹幕/@/创作者档案头像同口径；漏一处就是「详情页创作者筹码没头像」。
  GPUI 壳不走浏览器 CSP，但仍须封面档位与预热一致（见 `.agents/skills/hongguo-dev/references/gpui.md` 已知坑「封面成品图」）。

## 9. 互动操作
全部 **body = gzip JSON**（`Content-Encoding: gzip`）+ reading 轻签名头 +
**登录 cookie + x-tt-token**；无强签名校验（旧 `x-reading-request`
也过，x-helios/x-medusa 不带也过）。响应 `code==0` 即成功。

**评论与弹幕在服务端是两套参数校验**：评论区 comment/list 用弹幕形态
（business_param 带弹幕字段 + server_channel=1000）会被拒（110001/103001），
弹幕形态（comment_source=601）不受影响——两族参数不可混用。

### 9.0 评论区列表 `POST /novel/commentapi/comment/list/{group_id}/v1/`
```json
{
  "aid": 8662,
  "business_param": { "book_id": "<series_id>", "need_count": true, "req_type": 0 },
  "comment_source": 4,
  "comment_type": 4,
  "compliance_status": 0,
  "count": 20,
  "cursor": "",
  "group_id": "<vid>",
  "group_type": 30,
  "server_channel": 18,
  "sort": 1
}
```

- 与弹幕形态（见第 5 节 danmaku_payload）的差异：business_param 只有
  `book_id/need_count/req_type` 三字段，`server_channel=18`（弹幕 1000）
- `need_count: true` 让响应 `common_list_info.total` 带评论总数
  （互动栏「💬 N」计数的数据源）
- 回复列表可用（独立端点 reply/list，见 9.0.1）

### 9.0.1 回复列表 `POST /novel/commentapi/reply/list/{comment_id}/v1/`
**路径参数是被展开的评论/剧评 id**（不是 group_id）。两个维度同一端点
但请求形态两套，逐字段照抄：

**单集评论维度**（group_type=30，`group_id`=vid）：

```json
{
  "aid": 8662,
  "business_param": { "book_id": "<series_id>", "need_count": false },
  "comment_id": "<comment_id>",
  "comment_source": 504,
  "comment_type": 4,
  "compliance_status": 0,
  "count": 10,
  "cursor": "",
  "group_id": "<vid>",
  "group_type": 30,
  "server_channel": 18
}
```

**剧评维度**（group_type=1，`group_id`=series_id）：

```json
{
  "business_param": { "book_id": "<series_id>", "need_count": true, "real_level": 2 },
  "comment_id": "<comment_id>",
  "comment_source": 501,
  "comment_type": 2,
  "count": 10,
  "group_id": "<series_id>",
  "group_type": 1,
  "server_channel": 34
}
```

- **两维度分叉点**：comment_source（504 评论 / 501 剧评）、comment_type
  （4/2）、server_channel（18/34）、顶层 aid（评论维度带，剧评维度不带）、
  compliance_status（只有评论维度带）、business_param（剧评多 `real_level:2`）
- **cursor 纪律**：评论维度首页是**显式空串**；剧评维度**首屏不带 cursor
  键**（与 comment/list 剧评形态同款纪律）。翻页都是把响应
  `comment_list_info.cursor` 的数字串（"10"/"20"…）原样回传；剧评维度
  `need_count` 首页 true、翻页 false（两维度同款）
- **响应结构与 comment/list 不同**：`data.{comment, comment_list_info,
extra, reply_list}`——分页在 `comment_list_info.{cursor,has_more,total}`
  （不是 common_list_info），条目在 `reply_list[]`（不是 data_list）
- **回复条目**：`{Common, expand, reply_id, reply_to_comment_id,
reply_to_reply_id, reply_to_user_info, stat, sub_reply, user_action}`——
  ⚠️ 回复体在键名**大写的 `Common`** 下（上游序列化怪癖，解析兼容大小写）；
  `Common.content.text`（含 `[表情]` 代码）、`Common.user_info.base_info`、
  `Common.create_timestamp`；点赞数在顶层 `stat.digg_count`、我的点赞态在
  顶层 `user_action.user_digg`（不在 Common 里）
- `reply_to_user_info.base_info.user_name` 是被回复人昵称（「回复 @xxx」）；
  `reply_to_reply_id` 非空 = 这是对「回复」的回复（多级）
- 列表数据源（数据面字段）：`expand.score`/`score_suffix_text` 也在
  `data.comment.expand`（剧评本体）在场

### 9.0.2 回复的点赞 = 评论点赞同款
对一条**回复**点赞就是 9.2 的评论形态（`object_type=8`、`comment_type=4`、
business_param 带 shark_param），`object_id` 传 **reply_id**。无独立端点。

### 9.1 视频点赞 / 取消 `POST /novel/articleapi/do_action/v1/`
```json
{
  "action_category": 1,
  "action_reason_remark": "like_click",
  "action_type": 3,
  "business_param": {
    "book_id": 0,
    "has_aigc_content": false,
    "modify_count": 0,
    "shark_param": {
      "enter_from": "MainFragmentActivity",
      "page_list": "MainFragmentActivity",
      "previous_page": ""
    },
    "video_id": "<series_id>"
  },
  "object_id": "<vid>",
  "object_type": 6
}
```

- `action_type`：**3 点赞 / 4 取消**；`object_type=6`（视频），`object_id=vid`（分集）
- `business_param.video_id` 填的是 **series_id**（字段名与语义不符，照抄）
- 点赞计数在响应 `action_cnt_data["<vid>"]`（服务端延迟统计，常为 0，别信）

### 9.2 评论点赞 / 取消 `POST /novel/commentapi/comment/do_action/v1/`
```json
{"action_type":8,"business_param":{"shark_param":{...}},
 "comment_type":4,"object_id":"<comment_id>","object_type":8}
```

`action_type`：**8 点赞 / 9 取消**；`object_type=8`（评论对象）。
注意与 9.1 是**不同路径**（commentapi vs articleapi）。
响应 `code=0, data=null`；对**回复**点赞也是这形态（object_id 传
reply_id，见 9.0.2）。

### 9.2.1 剧评点赞 / 取消
同端点换剧评形态，**三处与评论点赞不同，照抓包别合并**：

```json
{
  "action_type": 8,
  "business_param": {},
  "comment_type": 2,
  "object_id": "<review_id>",
  "object_type": 2
}
```

- `object_type=2`（评论是 8）、`comment_type=2`（评论是 4）、
  **`business_param` 是空对象**（评论带 shark_param）
- 取消点赞 = `action_type: 9`，其余不变

### 9.3.0 弹幕拉取滚窗协议 `POST /novel/commentapi/comment/list/{vid}/v1/`
弹幕形态（`comment_type=20 / comment_source=601 / server_channel=1000 /
group_type=30 / count=90`）不变，但**不是一次拉全，是 30 秒窗滚动**：

- **首窗**：`business_param.start_offset_time` = 起播位置（ms），
  `cursor=""`；`business_param` 只有
  `book_id / start_offset_time / playlet_item_duration / need_danmaku_guide_type:[]`
  四键，`playlet_item_duration` 是**本集真实时长**（video_model 的
  video_duration，例 199000）
- **推进**：响应 `common_list_info.cursor`（JSON 串）**原样回传**，请求
  `start_offset_time` 推进到其 `end_offset_time`（[0,30000) → 下窗 30000）；
  每到窗口边界拉下一窗（+30s 一发）
- cursor 内带 `danmaku_window_count`（每窗弹幕数，服务端下发）
- ⚠️ **设备风控分决定弹幕量**：`x-medusa`/`x-helios` 是被服务端真实校验
  的风控头（换值/去掉即拒；x-ladon/x-argus 不校验）。我们的
  签名占位实现整包自洽能过验签，但被判低信任档——**每窗只回少量条目即
  has_more=false**（热剧 6~45 条/窗；官方真机 55 条起步且按窗口
  计数 200+）。逐窗滚动拉取下每窗都有产出，仍优于一次拉全；全量需真
  medusa 载荷（native 风控 SDK，暂无路线）
- ⚠️ 传输形态（登录态/Cookie/gzip body/klink_egdi/设备档案/UA）与弹幕量
  **全部无关**——分流只在签名头内容本身

### 9.3 弹幕 / 评论发送 `POST /novel/commentapi/comment/add/v1/`
```json
{
  "aid": 8662,
  "business_param": {
    "book_id": "<series_id>",
    "ignore_urge_rule": false,
    "offset": 128912,
    "shark_param": {
      "aid": "8662",
      "enter_from": "MainFragmentActivity",
      "page_list": "MainFragmentActivity",
      "previous_page": "",
      "type": "short_play"
    }
  },
  "commit_source": 1500,
  "data_type": 20,
  "group_id": "<vid>",
  "group_type": 30,
  "text": "..."
}
```

- 与拉取同一评论体系：`group_id`=vid、`group_type=30`、`book_id`=series_id
- **弹幕与普通评论只差三个字段**：

|                       | 弹幕        | 评论 |
| --------------------- | ----------- | ---- |
| data_type             | 20          | 4    |
| commit_source         | 1500        | 3    |
| business_param.offset | 播放位置 ms | 0    |

- **评论形态（data_type=4）business_param 另有四字段**：
  `has_aigc_content:false`、`log_extra:{}`、`preset_text_id:""`、
  `text_feature:{}`，且 shark_param 是**素形态**（不带 aid/type——那俩是
  弹幕专属）。带旧形态也能过，但按抓包原样对齐防风控收紧
- 响应 `data.comment_info.comment_id` 是新评论的 id（发弹幕成功后本地
  乐观插入用 `expand.offset_time = offset`）

### 9.3.2 剧评（整剧评论）列表 + 发送
**列表** = 同端点换形态：`POST /novel/commentapi/comment/list/<series_id>/v1/`，
body 与 9.3 拉取同族但维度换剧：`group_id=<series_id>`、`group_type=1`、
`comment_source=1`、`comment_type=2`、`server_channel=34`、`count=10`、`sort=1`、
business_param 照抓包全量。**首屏不带 cursor 键**；翻页回传上一页响应
`common_list_info.cursor` 的 JSON 串原样：`{"session_id":"…","offset":10}`
（每页 +10，服务端按 session 维持上下文）。

响应：`common_list_info.{total, has_more, cursor, log_extra}` +
`data_list[].{comment, data_type}`；每条评分在 `comment.expand.score`
（**十分制字符串**，"7"/"9"/"10"）与 `comment.expand.score_suffix_text`
（"观看1小时后点评"——官方按观看时长生成的后缀）；列表级
`data.extra.book_info.score` = **剧均评分**（"8.6"；空串 = 暂无评分）、
`data.extra.score_cnt` = 评分人数、`collectors_count`。

**发送** = `POST /novel/commentapi/comment/add/v1/`，形态与评论/弹幕完全
不同（照抄抓包，一个字段都别改）：

```json
{
  "business_param": {
    "aigc_template_id": "",
    "aigc_template_text": "",
    "book_id": "<series_id>",
    "comment_tag_list": [],
    "from_famous_comment_id": 0,
    "has_aigc_content": false,
    "ignore_urge_rule": false,
    "is_confirm_request": false,
    "offset": 0,
    "read_item_cnt": 0,
    "score": 10, // ★ 十分制评分（5 星 ×2）随发送走
    "support_para_audio_play": false,
    "text_feature": {},
    "video_is_muted": 0
  },
  "comment_type": 0, // 评论 4/弹幕 20——剧评是 0
  "commit_source": 12, // 评论 3/弹幕 1500/回复 9——剧评是 12
  "data_type": 2, // 评论 4/弹幕 20——剧评是 2
  "group_id": "<series_id>",
  "group_type": 1,
  "image_data": [],
  "rich_text": [],
  "text": "…"
}
```

**发送侧不得混入列表侧参数**（comment_source/comment_type/server_channel）
或回复侧 `commit_source=9`：服务端返回 **103008「无社区功能」**——报错
语义与参数错误毫无关系，只能逐字段对照抓包排除。

### 9.3.1 回复 `POST /novel/commentapi/reply/add/v1/`
回复**不走 comment/add 带回复字段**，是独立端点。body 与评论形态同构，
另加顶层 `reply_to_comment_id`（被回复的评论 id）；回复「回复」再加
顶层 `reply_to_reply_id`（被回复的那条回复 id，多级同端点，两维度同款）。
差异字段：`commit_source: 9`（评论 3 / 弹幕 1500）。

**响应是完整回复对象回显（重要）**：`data.reply` 与
reply/list 条目**同构**——`Common.{content.text, create_timestamp,
user_info.base_info.{user_id 数字, user_name, expand_user_avatar}}`、
`stat`、`user_action`、`reply_id`、`reply_to_*` 全带（user_tag 还带
「我」标记）。官方 App 把这个对象**直接插进回复列表**当 UI 数据源
——只取 reply_id 手拼条目会缺头像/昵称/userId（删除按钮判定失效），
效果与官方 App 两样。comment/add 同理：
响应 `data.comment_info` 是完整评论对象（含 `expand.score` 剧评评分
回显），前端直插列表。

**剧评回复**——同端点换剧评
形态，与单集评论回复的差异照抄：

```json
{
  "business_param": {
    "book_id": "<series_id>",
    "from_famous_comment_id": 0,
    "has_aigc_content": false,
    "ignore_urge_rule": false,
    "is_confirm_request": false,
    "log_extra": {},
    "offset": 0,
    "read_item_cnt": 0,
    "score": 0,
    "support_para_audio_play": false,
    "text_feature": {},
    "video_is_muted": 0
  },
  "commit_source": 13,
  "data_type": 2,
  "group_id": "<series_id>",
  "group_type": 1,
  "reply_to_comment_id": "<review_id>",
  "text": "…"
}
```

- `commit_source=13`（评论回复 9 / 剧评本体发送 12 / 剧评回复 13——
  四个值各管一摊，别混）；`data_type=2`、`group_type=1`
- **顶层不带 aid**（评论维度回复带 `aid:8662`，剧评维度不带）
- business_param 是剧评发送同款全量字段组，`score` 恒 0（评分只随
  剧评本体走）；回复「回复」加顶层 `reply_to_reply_id`
- 表情以 `[名字]` 文本码直接进 `text`（`[爱慕]` 入库原样），
  服务端无表情特殊字段

### 9.3.3 删除自己的评论 / 剧评 / 回复 `POST /novel/commentapi/comment/del/v1/`
```json
{ "comment_id": "<id>", "data_type": 9, "service_id": 2 }
```

- `data_type` **恒 9**（删除语义，与发送侧 data_type 无关）
- `service_id`：**2 = 剧评，4 = 评论/回复**（与列表响应里
  `common.service_id` 的取值同源）
- 响应 `code=0` + `BaseResp.StatusCode=0` 即成功，data 为 null

### 9.4 收藏（追剧/书架）`POST /reading/bookapi/bookshelf/video/update/v`
```json
{"is_cancelled":false,"shark_extra":{...埋点},
 "update_bookshelf_video_list":[{"book_id":"<series_id>","book_type":2,
   "modify_time":1791202503400,"video_shelf_operate_type":0}]}
```

- `video_shelf_operate_type`：**0 收藏 / 1 取消**。取消时使用书架返回的原始
  `book_id`（未提供时用 `series_id`）和该条目的 `book_type`，不将混合类型
  统一改写为 2。APK 的同步队列逐条携带类型；真实书架也可返回 3、4。
- shark_extra 其余字段：`inactive_type:"0"`、`is_active_behavior:"true"`
  （字符串形态，与 enter_from 等并列）
- 列表查询是配套的 `GET /reading/bookapi/bookshelf/video/list/v?target_user_id=`
  （target_user_id = 登录 uid；`data.video_shelf_info[]` 是书架快照）。
  批量取消后以重新拉取的完整快照确认每条记录都已消失；不能以更新接口
  `code=0` 直接判为删除成功。

### 9.4.1 观看进度云上报
2026-11-10 官方 APK 的《全球死考》匿名观看上报均走
`api5-normal-sinfonlinea.fqnovel.com`。触发事件见 9.4.2。

**`POST /reading/bookapi/read_history/update/v`** —— `book_id`/`vid` 是
JSON **数字**（精度内直接发数字）：

```json
{
  "update_datas": [
    {
      "book_id": 7690797206416133145,
      "book_type": 2,
      "chapter_index": 0,
      "current_play_position": 10000,
      "digged_count": 0,
      "duration": 0,
      "episode_cnt": 0,
      "is_delete": false,
      "is_interactive_game": false,
      "is_listen_mode": false,
      "is_multi_season": 0,
      "meet_guide_comment_tag": false,
      "origin_novel_book_id": 0,
      "player_accumulate_total_time": 10000,
      "read_timestamp_ms": 1791266476339,
      "recent_reads": 0,
      "retain_video_play_time": 0,
      "season_index": 0,
      "series_play_cnt": 0,
      "tone_id": 0,
      "update_timestamp_ms": 1791266476339,
      "use_soft_delete": false,
      "user_digg": false,
      "user_playlet_comment_flag": false,
      "vid": 7690802329313872921,
      "vid_index": 1
    }
  ]
}
```

**`POST /reading/bookapi/read_progress/upload/v`** —— `book_id`/`item_id`
是**字符串**：

```json
{
  "books": [
    {
      "book_id": "7690797206416133145",
      "book_type": 2,
      "channel_id": 0,
      "check_timestamp": false,
      "cur_channel_id": 0,
      "current_play_time": 10000,
      "is_listen_mode": false,
      "is_local_book": false,
      "item_id": "7690802329313872921",
      "listen_and_read": false,
      "page_index": 0,
      "page_progress_rate": 0,
      "paragraph_offset": 0,
      "player_cumulative_total_duration": 10000,
      "progress_type": 0,
      "read_timestamp_ms": 1791266476339,
      "tone_id": 0,
      "vid_index": 0
    }
  ]
}
```

- **匿名播放**的 `read_history/update` 发送 **1 基集号**，官方 App 实抓首集、ep13 分别为 1、13。
  **登录账号**的历史更新发送 **0 基索引**，列表与删除也是 0 基。2026-11-13 在隔离 Tauri 实例登录后实播末集：内部第 786 集发送 785，列表原值返回 785；下一季第 1 集发送并返回 0，客户端分别解析为 786/786 与 1/250。相同 vid 与更新时戳吻合；上报后首次列表仍返回旧值，稍后才可见新记录，不能用一次立即读取判断写入结果。
  `read_progress/upload` 通过 `item_id` 标识短剧分集，实抓首集与 ep13–21 的
  `vid_index` 都是 0。
- 两条匿名请求都用当前设备的 MetaSec v5 会话和 Cronet 六头，`read_history/update` 的 `update_timestamp_ms` 为 0。片内位置与累计播放时长分别记账。
- 官方匿名切到《全球死考》第 13 集时曾上报当前位置 0、累计 20,563 毫秒。连续复测同样在位置 0 上报累计 15,559 毫秒；回到第 13 集时上报已保存的位置 40,522 毫秒，累计为 72,097 毫秒。

### 9.5 互动状态列表 `GET /reading/ugc/action/mget/v`
query 业务参数：`action_type=3, count=100, offset=0,
object_type_list=6,15,10`。返回**用户互动过的视频列表**（不是单集查询）：
`data.mixed_data_list[].video_data{vid, series_id, user_digg, digged_count,
user_digg_timestamp_ms, video_detail{followed, followed_cnt, series_title}}`。
用途：打开播放页时 best-effort 回显「已赞/已追」状态（列表 100 条内匹配
vid / series_id）；单集精确查询接口未抓到。

### 9.6 表情域
官方评论输入框的表情面板已是**四档**（面板图标：🔍 搜索 / 😀 系统表情 /
♡ 自定义 / GIF 第三方）。前三档与发送形态逐条如下。

#### 9.6.1 表情列表 `GET /reading/ugc/comment/emoticon/v`
query 业务参数：`count` / `offset` / `search_type` / `keyword`（`keyword` 仅
搜索档与自定义档带）。`search_type` 四档：

| search_type | 官方面板 tab id | keyword | 抓包实证 |
| --- | --- | --- | --- |
| 1 | （搜索页，独立入口） | 用户输入（**带 `+` 前缀 = 前缀匹配**） | 逐字输入时抓到 `+c` → `+ca` → `+cat` |
| 2 | 服务端动态 tab（GIF） | 无 | `count=100&offset=0`，`has_more=true&next_offset=100`（分页） |
| 3 | `emoticon` | 无 | `count=99&offset=0`；**收藏前后都返回空列表**，面板无对应入口 → 本仓不实现 |
| 4 | `profile`（♡ 我的表情） | `profile`（恒定） | `count=49&keyword=profile&offset=0` |

- 官方每次打开表情面板会**并发**拉 2 / 3 / 4 三档（同一毫秒发出）
- APK 逆向（`KmpSaasEmojiViewModel`）确认固定 tab id 是
  `emoji`（本地系统表情，**无网络请求**）/ `profile` / `emoticon`，其余 tab
  由服务端下发
- ♡ 档（`search_type=4`）是**我的表情**：我上传的与我收藏的在**同一列表**

响应 `data`：`{info_list:[...], has_more:bool, next_offset:int}`。条目字段：

```json
{
  "id": "6996174263220784397",
  "web_uri": "https://p26-im-emoticon-sign.byteimg.com/xxx~tplv-3jr8j4ixpe-resize:450:450.jpeg?lk3s=…",
  "dynamic_url": "https://p26-im-emoticon-sign.byteimg.com/xxx~tplv-3jr8j4ixpe-resize:450:450.gif?lk3s=…",
  "width": 450, "height": 450, "format": "", "image_type": 2,
  "thumb_nails": [{"web_uri": "", "dynamic_url": "…resize:100:100.gif", "width": 100, "height": 100, "format": ""}],
  "image_name": ""
}
```

- `image_type`：**1 = 静态图 / 2 = 动图**（第三方 GIF 档恒 2）
- `format` 与 `image_name` 官方条目**恒空串**（别当缺省值省掉）
- 自定义表情（`search_type=4`）的条目另带 `expand_web_url`（展开大图）
- 官方面板在第三方档顶部标注「内容来自于第三方」

#### 9.6.2 图片上传 `POST /reading/reader/upload/picture/`
- query：`need_encrypt=0`
- body：**multipart/form-data**（**不 gzip**——reading 族其余接口才 gzip），
  字段名 `picture`，`Content-Type: application/octet-stream`，
  `Content-Transfer-Encoding: binary`，带 `Content-Length`
- 响应：`{"code":0,"web_uri":"tos-cn-i-<bucket>/<hash>",
  "data":"https://p0-reading-private.fqnovel.com/…~tplv-s85hriknmn-jpeg.jpeg?lk3s=…&policy=…"}`
  ——`data` 是可直接引用的完整签名 URL（评论 `image_data.web_uri` 填它），
  `web_uri` 是对象 key

#### 9.6.3 添加 / 删除「我的表情」 `POST /reading/ugc/comment/emoticon/collect/v`
body（**扁平** JSON，6 个字段恒在场；gzip；官方按 key 字母序序列化）：

```json
{"collect_type":1,"image_height":449,"image_id":"7305929666710342938",
 "image_type":2,"image_url":"https://p26-im-emoticon-sign.byteimg.com/…webp?…",
 "image_width":425}
```

三种场景形态：

| 场景 | collect_type | image_id | image_url | image_type |
| --- | --- | --- | --- | --- |
| ♡ 档「+」上传本地图片 | 1 | `""` | 9.6.2 返回的 `data` 完整签名 URL | 1 |
| 长按表情 / 长按评论附图「添加到表情」 | 1 | **源表情 id** | 该表情的静态 URL | 1 / 2 |
| 长按 ♡ 档里的表情「删除表情」 | 2 | 我的表情 id | 我那份表情的 `web_uri` | 1 / 2 |

- `image_url` 取值照官方 `ImageData` 拼接规则（`oi2.s.o`）：
  `dynamic_url ?: web_url ?: web_uri`（`expand_web_url` 不参与）。
  收藏动图表情传的仍是**静态** `web_uri`（`image_type` 仍是 2）
- 响应：添加回 `data.image_data` = 落库后的表情对象（带 `id` 与
  `expand_web_url`）；**删除回 `data.image_data: null`**（没有可回显对象）
- 官方 UI 入口：面板内长按表情、长按评论里的附图 → 弹「添加到表情」；
  长按 ♡ 档里的表情 → 弹「删除表情」（删除还要二次确认「确定删除表情吗？」）
- **删除也是同一端点**（`collect_type=2`），没有独立删除接口
- 官方 ♡ 档的「上传自定义表情」= **上传（9.6.2）→ 收藏（9.6.3）**两步
- 重复收藏服务端会拒：回 `{"code":101066,"message":"已添加过该表情"}`；
  另一种形态是 `code=0` 但 `data.image_data` 为空（表情已在 ♡ 档里，
  服务端不回显）。两种都按「服务端拒绝」处理，错误原文透传给用户

#### 9.6.4 评论附图（`comment/add` 的 `image_data`）
评论发送（9.3，`data_type=4`/`commit_source=3`）在附图时 body 顶层多
`image_data`，表情类另带 `business_param.emoji_scene_type`：

```json
{
  "commit_source": 3, "group_id": "<vid>", "group_type": 30, "data_type": 4, "text": "",
  "image_data": [{
    "web_uri": "…", "width": 196, "height": 196, "format": "", "id": "6996174263220784397",
    "dynamic_url": "…", "image_type": 2,
    "thumb_nails": [{"web_uri": "", "width": 100, "height": 100, "format": "", "dynamic_url": "…"}],
    "image_name": ""
  }],
  "business_param": { …, "emoji_scene_type": 2 },
  "aid": 8662
}
```

| 场景 | `image_data` 条目 | `emoji_scene_type` |
| --- | --- | --- |
| 系统表情（😀 档） | **不带**（纯文本码 `[微笑]` 进 `text`，服务端无表情字段） | — |
| 第三方 GIF（GIF 档） | 表情对象全量（`id`/`dynamic_url`/`thumb_nails`/`image_name` 在场，`image_type=2`） | **2** |
| 自定义表情（♡ 档） | 表情对象全量（`image_type=1`，另带 `expand_web_url`） | **4** |
| 本地图片（输入框「图片」钮） | 只有 `web_uri`（= 9.6.2 的 `data`）+ 宽高 + `format` + `image_type=1` | **不带** |

- **本地图片是「发表时才上传」**：选图后**无任何请求**，点发表才打
  9.6.2，再带 `image_data` 发评论
- 响应 `data.comment_info.common.content.image_data_list.image_data[]` 回显
  附图（另带 `expand_web_url` / `web_url` 缩略形态 `-image-v1:300:0.heic`）；
  纯图片评论的 `text` 为空串（`content_type=2`）

### 9.4.2 上报时机与历史页口径
官方 APK 7.4.3.32 匿名会话，实测《全球死考》第一季第 1、13、14 集及第二季首集：

- 首次进剧发 `read_history/update` 和一集的 `read_progress/upload`，位置与累计都可为 0。
- 切集、回访只更新新集历史，起点可以是 0 或该集已保存位置。回到第 13 集没有再次请求单集模型。
- 暂停、恢复、打开选集面板、拖动及连续播放 65 秒期间没有出现额外的历史或进度请求。播放累计时长随实际播放增加，跳转目标位置单独处理。
- 播放一段后离开播放器，先更新当前集历史，再把已看过的各集最新进度合批发送。实测长播退出发了 3 集，约 9 秒退出发了 2 集，约 3 秒回访退出没有新增请求。Tauri 用 5 秒实际播放作为短退出门槛，精确边界尚未实测。
- 用「系列剧」切到另一季，先更新旧季当前集历史，再更新新季选中集历史，最后上传进度批包，新季在前，旧季在后。新季初播的位置与累计均为 0。切回原季时续播第 14 集的 15,514 毫秒位置，累计 197,722 毫秒。两个方向的请求均返回 `code=0`。

以下节拍来自参考桌面端 v1.1.6（提交 `7800cf43f`），仍用在桌面原有登录态逻辑中：

- **起播 5s 首报**：成对双接口，`current_play_position` 恰为 5000；
- **每 ~60s 播放时长**：仅 `read_progress/upload`（暂停期间不计时）；
- **暂停**（含开选集面板这类 UI 引发的暂停）：成对双接口，当前进度；
- **切集**：旧集成对上报收尾位置 + 新集 `read_progress/get`，新集开播后
  自己的 5s 里程碑再报；
- **关窗口不上报**（最后一条流量就是最后事件的上报，无 close flush）。

原有桌面节拍（
`src/features/player/hooks/history-cadence.ts` ↔
`crates/hongguo-gpui/src/home/history_cadence.rs`）：**上报心跳与 5 秒落盘
节流解耦**，按播放位置判定节拍——新剧起播 5s 首报；**同剧切集立即报新集**
（历史行按剧聚合）；之后每 60s 一拍（暂停不计时）；回跳（以及 >60s
的前跳）立即补；暂停、切集和退出收尾（仍守 <5 秒不建行的门槛）。Tauri 匿名会话使用上面的 APK 实测口径。两种模式都保留每次播放位置采样，落盘独立节流。
上报落定后把 `watch-history` / `local-history` 查询标记过期但**不立刻重拉**
（`refetchType: 'none'`），历史页下次打开必拉新行。

> 为什么不能挂在落盘/帧事件上：首报会被 5 秒落盘
> 窗口量化到 5–10 秒；而「每 60s 一拍」的计数只在真正上报时自增，恒定卡在
> 1，长集播放时云端进度整集停在首报值。

「历史」页筛选口径：**已看完 = episode_cnt>0
且已看到最后一集**（`vid_index+1 >= episode_cnt`），与片内进度无关；
未看完取反；搜索为纯客户端标题过滤（placeholder：搜索看过的剧/收藏的剧/
点赞的剧/预约的剧）。

## 抓包数据文件
抓包工作流在仓库 `captures/`（gitignore，持久保留）：

- `addon.py`：mitmproxy dump 脚本（目标域名过滤，输出 JSONL，
  `MITM_OUT` 可覆盖输出路径）；`flows-YYYYMMDD.jsonl` 为按日抓包产物
  （请求头/参数/响应 body b64+brotli）。
- `audit.py`：参数对齐审计——新接口/改接口必须先跑它逐字段对齐：
  `python captures/audit.py [接口名过滤词]` 输出每个接口抓包在场的
  query/form body 字段/cookie 键/关键头。addon 存的 cookie 是逗号分隔
  （audit 已兼容）；`d_ticket` 是服务端历史下发凭据（本仓无来源），
  不算丢参。

1. `mitmdump -p 8080 -s captures/addon.py`（pip 装 mitmproxy ≥12；
   首次运行在 `~/.mitmproxy/` 生成 CA 并信任进系统——macOS 钥匙串 /
   Windows 证书存储）
2. 官方 App 走模拟器抓包：`adb push captures/hg-capture-apply.sh
   /data/local/tmp/` + `adb shell sh /data/local/tmp/hg-capture-apply.sh`
   应用 CA bind-mount + 封 QUIC（重启模拟器后重跑），再
   `adb shell settings put global http_proxy 10.0.2.2:8080` 指向 mitmdump
3. `python captures/ui.py dump|tap|shot` 驱动模拟器 UI（uiautomator；
   截图用 `adb pull` 落盘，**别用 PowerShell 重定向**——它会改写二进制）
4. 抓到的流量用 `python captures/flow.py <关键词> [--full]` 查（按端点/
   域名过滤，打印 query/body/响应）

⚠️ **模拟器 CA 装不上时的三个坑**（症状都是 mitmproxy
侧 `Client TLS handshake failed … does not trust the proxy's certificate`）：

1. **信任库真实路径是版本化 APEX**（`/apex/com.android.conscrypt@<版本>/cacerts`），
   未版本化的 `/apex/com.android.conscrypt/cacerts` 在本机镜像上是**空壳目录**，
   且 bind 到它会失败（脚本按通配符取真实目录）；
2. **CA 文件权限要 644 + root:root**——从 `/sdcard` 复制来的证书带
   media_rw 的 660 属主，App 进程读不到（日志里是
   `DirectoryCertificateSrc: … open failed: EACCES`）；
3. **SELinux 标签要 chcon 成 `system_security_cacerts_file`**——拷进
   `/data/local/tmp` 的默认标签是 `shell_data_file`，App 同样读不到。
