# 官方 7.4.7.32 启动→播放链路对照

结论先行：**「一直转圈/黑屏 + 取流空响应/取流未命中」是服务端不发货，不是解码或渲染问题。**
本仓 0.9.5 的请求体、端点、场景路由与 7.4.7.32 已基本同形；真正的差异在
**设备版本身份**（0.9.5 以 7.4.3.32 身份请求）和**同一 vid 的并发取流**。对接口径以本文的
官方静态证据为准，实测结论仍以抓包为准。

## 证据来源

- 目标包：`/Users/milo/Downloads/official-7.4.7.32.apk`
  - `sha256 = 1f593cac3bb4f81067efb023c0d72b57026214ba6991a3b2d5fe23daf26d1011`
  - `com.phoenix.read`、`versionName 7.4.7.32`、`versionCode 74732`、SDK 21–35、27 个 dex
  - 签名证书：`CN=novel`，证书 DER 的 MD5 = `56a962410c494bbaf0b58dba20cae56f`
  - `assets/ss.properties`：`meta_umeng_channel = update_64`、`release_build = 0a352dc_20261126`
- 静态分析产物：`/tmp/hg747/apk`（dex、cert、manifest），jadx 不在本机，按 dex 字节码 +
  Kotlin 序列化描述符还原字段名。
- 本仓代码：`crates/hongguo-*`（工作区未提交的对齐改动一并纳入）。

## 1. 包与版本身份

| 项 | 官方 7.4.7.32 实值 | 本仓 | 结论 |
| --- | --- | --- | --- |
| version_code / manifest_version_code / update_version_code | `74732` | `hongguo-signer::device::APP_VERSION_CODE` | 一致 |
| version_name | `7.4.7.32` | `APP_VERSION_NAME` | 一致 |
| channel | `update_64` | `BUILD_CHANNEL` | 一致 |
| bdinstall `sdk_version` | `4.3.2-rc.44.1-bugfix`（`classes22` → `j90.j.b`） | `OFFICIAL_SDK_VERSION` | 一致 |
| bdinstall `sdk_version_code` | `0x1805aa43` = `403024451`（`com.bytedance.bdinstall.t.<clinit>`） | `OFFICIAL_SDK_VERSION_CODE` | 一致 |
| bdinstall `git_hash` | `30e8a4b` | `OFFICIAL_GIT_HASH` | 一致 |
| bdinstall `sdk_target_version` / `sdk_flavor` | `30` / `cnInner` | 同值 | 一致 |
| `sig_hash`（md5(cert_der)） | `56A96241...`（见上） | `OFFICIAL_SIG_HASH` | 一致 |
| 注册代际 | —— | `REGISTER_REGIME = "74732:4.3.2-rc.44.1-bugfix"` | 工作区改动，正确 |

这组常量是 0.9.5 与 7.4.7.32 之间**静态可见的系统性身份差异**：`x-medusa` 密文、
query 的 `version_name`、UA 与注册模板同源，旧身份在服务端看来是 7.4.3.32 客户端，
这也是「同设备同参数、只有内容类型不同就 0 字节」最合理的解释（待真机确认）。

## 2. 播放相关端点（`classes16` = `seriessdk` 模块，RPC 注解字符串）

```
POST /novel/player/video_model/v1/                       单集取流
POST /novel/player/multi_video_model/v1/                 批量（无场景）
POST /novel/player/multi_video_model/:dr_scene/v1/       批量（player / preload）
POST /novel/player/multi_video_detail/v1/                分集档案（无场景）
POST /novel/player/multi_video_detail/:dr_scene/v1/      分集档案（player / preload）
POST /novel/player/video_detail/v1/                      详情页头
POST /novel/player/album_detail/v1/                      合集
POST /novel/player/multi_video_detail/dynamic_data/v1/   动态数据（新增）
```

本仓 `crates/hongguo-api/src/params.rs` 的路径常量与上表逐条对齐；`dynamic_data` 未使用，
不进播放链路。

## 3. 单集取流请求体

Kotlin 序列化描述符实测的请求字段名（`GetVideoModelRequest$a.<clinit>`）：

```
video_id, biz_param, content_type, mixed_video_id_map, NovelCommonParam
```

> `content_type` 就是内容类型字段，**不是** `video_content_type`（后者只出现在
> `UgcVideoDetail` 等响应模型里）。本仓 `SingleModelPayload.content_type` 正确。

`biz_param`（`GetVideoBizParam`）描述符字段：

```
video_platform, need_all_video_definition, use_os_player, video_id_type, from_video_id,
device_level, source, need_mp4_align, image_shrink_datas_str, screen_width_px, item_map,
caller_scene, detail_page_version, use_server_dns, use_server_dns_scene, expire_strategy,
disable_digg_stat, disable_video_relate_book, open_playlet_extend_param,
multi_lang_landing_hint, multi_lang_landing_hint_map
```

构建逻辑在 `oy4.b.a(vid, platform, useOsPlayer, idType, content_type, source, fromVideoId,
dns, expireStrategy)`：

1. `video_platform` 缺省 `Outer(3)`；
2. `need_all_video_definition` / `need_mp4_align` 取 `SeriesResolutionABValue`（`series_resolution_v635`）；
3. `use_os_player` 走调用方入参（普通播放 `false`，显式重拉 `true`）；
4. **`multi_video_model_opt_v668` 关闭时写 `video_id_type`，开启时改写顶层 `content_type`**，二者互斥；
5. `source` 由 `VideoDetailSource` 给出（`FromPlayer = 4`、`FromVideoFeedTab = 9`）；
6. `device_level` 按机型档位（`Low 1` / `Middle 2` / `High 3`，桌面按 `High`）；
7. 有 DNS 配置时写 `use_server_dns` + `use_server_dns_scene`；
8. `expire_strategy` 取自 `VideoModelExpireStrategy`，默认 `NONE`（空串即不写），
   landing cache 场景才传 `COLD_START`。

本仓 `single_model_payload` 覆盖 1–5 与 7，`expire_strategy` 不发送。一致性判定：**普通播放路径
官方也不携带**，不影响发货。

枚举值（`VideoContentType`，序列化为 int）：`ShortSeriesPlay 1`、`ScenePlay 2`、
`Movie 5`、`TelePlay 6`、`ShortPlay 7`、`PUGC 1001`、`Album 1003`、**`MotionComic 1004`**。
日志里的 `ct=1004` 即漫剧，`ct=6` 即电视剧。

`VideoPlatformType`：`Unknown 0`、`PlatformDouyin 1`、`UgcVideo 2`、`Outer 3`、
`PlatformXigua 4`、`Chameleon 5`、`Mixed 1024`；批量固定 `Mixed(1024)`。

`VideoSeriesIdType`：`VideoId 0`、`SeriesId 1`、`PostId 2`。

## 4. 批量预取请求体

`MGetVideoModelV2Request`：`mixed_video_id_map` + `biz_param` + `dr_scene` + `novel_common_param`。
构建在 `y75.d1.a(List, PrefetchSource, …, ww4.q)`：`video_platform=Mixed(1024)`、
`device_level` 按档位、`need_all_video_definition`/`need_mp4_align` 取 AB、可选 `use_server_dns`；
`dr_scene` 由 `PrefetchScope` 决定（`preload` / `player`）。

本仓 `player_model_request` 同形（`mixed_video_id_map` 按内容类型分组、`video_platform=1024`）。

## 5. 分集档案请求体

`GetVideoDetailRequest` / `MGetVideoDetailV2Request`：`series_id` + `biz_param` +
可选 `dr_scene` + 可选 `content_type`（官方播放器路径未写内容类型）。

差异点：官方 `TrailerDataCenter` 在播放器上下文显式写 `dr_scene = "player"`，预取写 `preload`；
本仓此前对所有 scoped 档案请求都写死 `preload`。已在本次改动中对齐（见下）。

## 6. 模型缓存与并发去重

`com.dragon.read.novelvideo.shortseries.ShortSeriesVideoModelCache`：

- `vid2ReqListenerMap`：同一 vid 的在途请求只有一发，其余挂监听复用结果；
- `vid2VideoModelDataMap`：命中直接返回，不再打网络；
- 响应 `data.video_model` 为空时抛 `Exception("videoModel is empty.")`，不静默重试。

服务端语义与之配套：**同一 vid 只发一次流，并发里落选的那一发拿 HTTP 200 + 0 字节**。
本仓 `play_url.rs` 的 `single_model_flight(vid)`（按 vid 的异步锁）与
`pending_model_prefetches` / `pending_model_prefetch`（按预取入口等待在途批量模型）即这两层。

## 7. 取流与播放

模型里 `video_model` 仍是 JSON 字符串，官方用 `VideoRef.extractFields` 解析后交给
`TTVideoEngine`（`PreloaderVideoModelItem` 预加载），URL、`spade` 参数形态与本仓解析一致；
7.4.7.32 没有把取流换成新的 VOD 播放协议（`com.bytedance.vcloud.PlayRequestJsonBuilder`
只用于播放器内部的 play request，不作为取流入口）。

## 已确认差异与本次处理

| 差异 | 处理 |
| --- | --- |
| 分集档案在播放器上下文应为 `dr_scene=player`（路径段同值），此前写死 `preload` | `params.rs` 新增 `DetailScene`，`detail_request` 按场景出路径与 `dr_scene`；播放侧补拉传 `Player`，详情页/预取保持 `Preload` |
| 注册结果完全无日志：注册被静默拒绝（`device_id=0`）时，外部表现就是「所有剧取流 0 字节」，无从定位 | `device/registration.rs` 增加成功/失败/限流三条日志，身份只打尾号 |
| 空响应错误只带 vid 与 ct，看不出请求形态 | 空响应消息补响应字节数 |

| 空响应错误只带 vid 与 ct，看不出请求形态 | 空响应消息补响应字节数；另把失败请求体打到 WARN，取流配置（场景路由/分组/全档/冷启动 DNS）每次刷新打一条 INFO |
| 单集端点对漫剧（ct=1004）不发模型，批量端点有货 | 按官方顺序改为**起播前入队批量预取**（`recentread.a.y` 的 `ww4.p` + `enqueue`），播放侧沿用 `b.i` 的缓存复用；不再对空响应补发（官方全空即报错） |

## 实机复现（2026-12-03，dev 实例，隔离数据目录）

启动日志确认身份已按新口径重建：
`[Device] 注册档案身份键与当前口径不符（version=74332 …），重建为 version=74732`；
取流配置读到 `场景路由=true 内容类型分组=true 全档=true 冷启动DNS=true`。

失败请求体（单集端点，HTTP 200 / 0 字节）：

```json
{"biz_param":{"detail_page_version":0,"device_level":3,"disable_digg_stat":false,
 "disable_video_relate_book":false,"from_video_id":"","need_all_video_definition":true,
 "need_mp4_align":false,"source":4,"use_os_player":false,"use_server_dns":true,
 "use_server_dns_scene":"cold_start_stage","video_platform":3},
 "content_type":1004,"video_id":"7663511184443722776"}
```

字段与 `oy4.b.a` 的官方组装逐项一致。逐项单变量对照，单集端点仍回 0 字节：

| 变量 | 取值 | 结果 |
| --- | --- | --- |
| `source` | 9（Feed）/ 4（Player） | 均 0 字节 |
| `video_platform` | 3（Outer）/ 1024（Mixed） | 均 0 字节 |
| `use_server_dns` | true（冷启动）/ false | 均 0 字节 |
| 内容类型字段形态 | `content_type=1004` / `video_id_type=0` | 均 0 字节 |
| 路径尾斜杠 | `/video_model/v1/` 与 `/video_model/v1` | 均 0 字节 |
| 设备身份 | 7.4.3.32 旧档案 / 7.4.7.32 全新注册 | 均 0 字节 |
| 登录态 | 登录账号 / 纯匿名 | 均 0 字节 |

传输层也已逐字节对齐：用 `HG_DUMP_REQ_DIR` 落盘的签名请求显示，单集与批量的 query、
`x-*` 头集合完全相同（仅 `_rticket` 时间戳不同），签名口径一致。

同一 vid 走批量 `multi_video_model/{scene}` 能拿到模型并出画（`[Player] loaded … duration=… size=…`）。
结论：**该端点不向本设备供漫剧模型**，与参数形态、身份、登录态、传输无关。

## 官方为什么能播：模型来源顺序

`com.dragon.read.component.shortvideo.impl.v2.data.b` 的取流核心（`d` → `e`）：

- `d` 先查内存缓存（`ww4.v`）与在途预取任务（`Ly75/d1.f`），命中直接返回；
- `e` 在磁盘缓存未就绪时 `ambArray` 竞速「磁盘模型」与「单集网络模型」，谁快用谁；
- 两条都空 → 抛 `获取video model失败，所有数据源均为空`；
- 批量端点只出现在预取侧（`b.h`，`y75.d1.a`），播放侧不直接调用。

也就是说官方的漫剧模型实际来自**预取批量写入的缓存**，单集网络只是兜底；我们此前只走单集，
预取未覆盖时就没有模型。现在「缓存 → 在途预取 → 单集 → 批量兜底」的取用顺序与官方一致。

## 取流顺序的落地（c8fc46c8）

`prepare` 在起播前对当前 vid 入队一次批量预取（场景 `preload`），随后走单集取流；
单集端点命中失败即按官方语义报错。实测：连续多集漫剧、真人剧均正常出画，
仅一个 vid 在「首页预取正在途」时仍出现一次单集空响应——此时官方靠 `d1.f`
在途任务复用（`b.i`，受 `recent_read_video_opt_v653.waitVideoModel` 控制），
我们这一层的等待仍以该 AB 为开关，AB 未开时不等待。

## 升级与匿名两条路径的实测

- **升级重建**：拿真实库副本（旧 `device_id 3594783036021163`、74332 档案）启动，日志
  `注册档案身份键与当前口径不符 … 重建为 version=74732`，**复用旧 device_id、未触发重新注册**，
  随后正常出画（走批量兜底）。说明旧身份加新版本字段服务端接受。
- **匿名**：空目录启动后自动注册到全新 `cdid` / `device_id`，无 `account`，漫剧同样靠批量兜底出画。

## 尚未实测 / 待验证

1. **单集端点的服务端策略**：客户端侧能控的变量已全部排除（见上表）。要拿到「为什么」只能依赖
   服务端回执或官方实抓（query 已逐字节一致，故只剩服务端内部策略）。
2. 并发判空窗口未量化：现由「同一 vid 串行 + 在途预取等待 + 批量兜底」覆盖，不再依赖该窗口。
3. `expire_strategy` 结论：官方默认 `NONE`（空串不写），普通播放不携带，已对齐。

## 复现与验证步骤

1. 用带本次改动的工作区构建，启动后看日志：
   - 成功：`[Device] 注册成功 device_id_tail=… install_id_tail=… new_user=… regime=74732:4.3.2-rc.44.1-bugfix`；
   - 失败：`[Device] 注册失败（retry=…）: …` / `注册被拒绝或限流`。
2. `guava.db` 的 `device_profile` 应出现 `version_name = 7.4.7.32`、`version_code = 74732` 的新档案。
3. 打开一部漫剧，日志应出现 `[PlayUrl] 单集参数 … contentType=1004 …` 后紧接
   `[PlayUrl] … 命中已取到的流` 或 `[Online] … 渐进流就绪`；若仍空，错误行会带 `（ct=1004，0B）`。

## 静态证据索引（可复现）

| 结论 | 位置 |
| --- | --- |
| 端点清单 | `classes16.dex` 字符串 `POST /novel/player/…` |
| 单集请求字段 | `seriessdk.com.dragon.read.saas.rpc.model.GetVideoModelRequest$a`（描述符） |
| 单集构建逻辑 | `oy4.b.a(…)`（`classes5.dex`） |
| 播放器取流调用 | `com.dragon.read.component.shortvideo.impl.v2.data.b.i(ww4.f,ZZ)` |
| 批量构建 | `y75.d1.a(List, PrefetchSource, …)`、`MGetVideoModelV2Request` |
| 档案场景 | `com.dragon.read.component.shortvideo.impl.datacenter.TrailerDataCenter.z(List)` |
| 模型去重缓存 | `com.dragon.read.novelvideo.shortseries.ShortSeriesVideoModelCache` |
| 注册常量 | `j90.j.b`（`classes22.dex`）、`com.bytedance.bdinstall.t.<clinit>`、`assets/ss.properties`、签名证书 MD5 |
