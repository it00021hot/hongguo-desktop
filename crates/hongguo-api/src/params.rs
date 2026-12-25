//! 官方 App 接口的请求体（静态类型承载）。
//! ⚠️ 字段值**照抄官方客户端**，改任何一个都会 110001 或 200+0；字段名一律
//! `#[serde(rename = "…")]` 显式声明服务端字面量（服务端命名风格不统一）。

use std::collections::BTreeMap;
use std::num::NonZeroU32;

use base64::Engine;
use hongguo_common::model::EpisodePlaybackMetadata;
use serde::Serialize;

/// commentapi 互动体系的枚举值（服务端契约：错一个数字即 103008「无社区功能」
/// 或 100103 PARAM_INVALID，三套体系互相只差一两个数字——集中声明，使用点只引用）。
pub mod interaction {
    /// `object_type`：互动对象类型。
    pub const OBJECT_TYPE_VIDEO: i64 = 6;
    pub const OBJECT_TYPE_REVIEW: i64 = 2;
    pub const OBJECT_TYPE_COMMENT: i64 = 8;
    /// 短剧（整部剧；追更的 do_action 对象）。
    pub const OBJECT_TYPE_SERIES: i64 = 10;

    /// `action_type`（articleapi do_action 动作码）：点赞 3/4 之外的动作。
    /// 追更 34 / 取消追更 35。
    pub const ACTION_TYPE_FOLLOW: i64 = 34;
    pub const ACTION_TYPE_UNFOLLOW: i64 = 35;

    /// 追更列表频道（get_user_action `action_channel`）。
    pub const ACTION_CHANNEL_FOLLOW: i64 = 9;

    /// `comment_type`：内容类型（剧评**发送**时是 0，列表 / 点赞是 2）。
    pub const COMMENT_TYPE_DANMAKU: i64 = 20;
    pub const COMMENT_TYPE_COMMENT: i64 = 4;
    pub const COMMENT_TYPE_REVIEW: i64 = 2;
    pub const COMMENT_TYPE_REVIEW_SEND: i64 = 0;

    /// `commit_source`：发送来源。
    pub const COMMIT_SOURCE_DANMAKU: i64 = 1500;
    pub const COMMIT_SOURCE_COMMENT: i64 = 3;
    pub const COMMIT_SOURCE_COMMENT_REPLY: i64 = 9;
    pub const COMMIT_SOURCE_REVIEW: i64 = 12;
    pub const COMMIT_SOURCE_REVIEW_REPLY: i64 = 13;

    /// `data_type`：负载类型（删除语义恒 9，与发送侧无关）。
    pub const DATA_TYPE_DANMAKU: i64 = 20;
    pub const DATA_TYPE_COMMENT: i64 = 4;
    pub const DATA_TYPE_REVIEW: i64 = 2;
    pub const DATA_TYPE_DELETE: i64 = 9;

    /// `group_type`：会话维度。
    pub const GROUP_TYPE_REVIEW: i64 = 1;
    pub const GROUP_TYPE_COMMENT: i64 = 30;

    /// `server_channel`：列表查询的服务端通道。
    pub const SERVER_CHANNEL_DANMAKU: i64 = 1000;
    pub const SERVER_CHANNEL_COMMENT: i64 = 18;
    pub const SERVER_CHANNEL_REVIEW: i64 = 34;

    /// `service_id`：删除接口的内容类型。
    pub const SERVICE_ID_REVIEW: i64 = 2;
    pub const SERVICE_ID_COMMENT: i64 = 4;

    /// 列表查询侧的 `comment_source`（与发送侧 `commit_source` 是两个枚举）。
    pub const LIST_SOURCE_DANMAKU: i64 = 601;
    pub const LIST_SOURCE_COMMENT: i64 = 4;
    pub const LIST_SOURCE_REVIEW: i64 = 1;
    pub const LIST_SOURCE_REVIEW_REPLIES: i64 = 501;
    pub const LIST_SOURCE_COMMENT_REPLIES: i64 = 504;
    /// 创作者主页的作品 tab（commentapi/user/profile：
    /// 详情页点创作者 → 主页，作品列表 tab_type=23 / sub_tab_type=22）
    pub const LIST_SOURCE_PROFILE_WORKS: i64 = 1506;
    pub const PROFILE_TAB_WORKS: i64 = 23;
    pub const PROFILE_SUB_TAB_WORKS: i64 = 22;
}

/// 表情域参数（列表端点用 `search_type` 分档，四档共用同一响应结构）。
pub mod emoticon {
    /// `search_type=1`：关键词搜索（`keyword` 带 `+` 前缀 = 前缀匹配）。
    pub const SEARCH_TYPE_SEARCH: i64 = 1;
    /// `search_type=2`：第三方表情库（GIF tab，分页 `offset`/`next_offset`）。
    pub const SEARCH_TYPE_THIRD_PARTY: i64 = 2;
    /// `search_type=4`：我上传的自定义表情（固定 `keyword=profile`）。
    pub const SEARCH_TYPE_MINE: i64 = 4;

    /// 自定义表情的 `keyword` 取值（官方恒为 `profile`）。
    pub const OWN_EMOTICON_KEYWORD: &str = "profile";

    /// `collect_type`：1 = 添加（收藏为我的表情）。
    pub const COLLECT_TYPE_ADD: i64 = 1;
    /// `collect_type`：2 = 删除（从我的表情里移除）。
    pub const COLLECT_TYPE_DELETE: i64 = 2;

    /// `image_type`：1 = 静态图 / 2 = 动图。
    pub const IMAGE_TYPE_STATIC: i64 = 1;

    /// `business_param.emoji_scene_type`：2 = 第三方表情 / 4 = 自定义表情。
    /// 本地图片评论**不带**该字段。
    pub const SCENE_TYPE_THIRD_PARTY: i64 = 2;
    pub const SCENE_TYPE_OWN: i64 = 4;
}

const SCOPED_DETAIL_PATH: &str = "/novel/player/multi_video_detail/preload/v1";
const PLAYER_DETAIL_PATH: &str = "/novel/player/multi_video_detail/player/v1";
const UNSCOPED_DETAIL_PATH: &str = "/novel/player/multi_video_detail/v1/";

pub const PLAYER_MODEL_PATH: &str = "/novel/player/multi_video_model/player/v1";
const PRELOAD_MODEL_PATH: &str = "/novel/player/multi_video_model/preload/v1";
const UNSCOPED_MODEL_PATH: &str = "/novel/player/multi_video_model/v1/";

/// 单集取流路径。
pub const SINGLE_MODEL_PATH: &str = "/novel/player/video_model/v1/";

/// 详情页头部元信息端点。
pub const VIDEO_DETAIL_PATH: &str = "/novel/player/video_detail/v1/";

/// 分集档案的场景路由（官方 `multi_video_detail/:dr_scene/v1` 的路径段与 `dr_scene` 字段同值）：
/// 播放器内补拉走 `player`，预取与详情页走 `preload`。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DetailScene {
    #[default]
    Preload,
    Player,
}

impl DetailScene {
    pub const fn path(self) -> &'static str {
        match self {
            Self::Preload => SCOPED_DETAIL_PATH,
            Self::Player => PLAYER_DETAIL_PATH,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Preload => "preload",
            Self::Player => "player",
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct DetailRequestPolicy {
    pub scoped: bool,
    pub scene: DetailScene,
    pub disable_digg_stat: bool,
    pub disable_video_relate_book: bool,
}

/// 分集详情 biz_param（字段名 = 服务端字面量）。
#[derive(Debug, Clone, Serialize)]
pub struct DetailBizParam {
    #[serde(rename = "caller_scene", skip_serializing_if = "Option::is_none")]
    pub caller_scene: Option<&'static str>,
    #[serde(rename = "detail_page_version")]
    pub detail_page_version: i64,
    #[serde(rename = "disable_digg_stat")]
    pub disable_digg_stat: bool,
    #[serde(rename = "disable_video_relate_book")]
    pub disable_video_relate_book: bool,
    #[serde(rename = "image_shrink_datas_str")]
    pub image_shrink_datas_str: String,
    #[serde(rename = "need_all_video_definition")]
    pub need_all_video_definition: bool,
    #[serde(rename = "need_mp4_align")]
    pub need_mp4_align: bool,
    /// ⚠️ 官方形态是**字符串**（如 "1078"），不是数字。
    #[serde(rename = "screen_width_px")]
    pub screen_width_px: String,
    #[serde(rename = "source")]
    pub source: i64,
    #[serde(rename = "use_os_player")]
    pub use_os_player: bool,
    #[serde(rename = "use_server_dns")]
    pub use_server_dns: bool,
}

/// 分集详情请求体。
#[derive(Debug, Clone, Serialize)]
pub struct DetailPayload {
    #[serde(rename = "biz_param")]
    pub biz_param: DetailBizParam,
    #[serde(rename = "dr_scene", skip_serializing_if = "Option::is_none")]
    pub dr_scene: Option<&'static str>,
    #[serde(rename = "series_id")]
    pub series_id: String,
}

/// 构造分集详情请求体。图片缩略规格与屏宽随设备档案
///（官方 1080 屏发 1081/99，宽度跟随设备屏宽，本仓档案 1078 与 tab/v 同源）。
pub(crate) fn detail_request(
    series_id: &str,
    policy: DetailRequestPolicy,
) -> (&'static str, DetailPayload) {
    let path = if policy.scoped {
        policy.scene.path()
    } else {
        UNSCOPED_DETAIL_PATH
    };
    let payload = DetailPayload {
        biz_param: DetailBizParam {
            caller_scene: None,
            detail_page_version: 0,
            disable_digg_stat: policy.disable_digg_stat,
            disable_video_relate_book: policy.disable_video_relate_book,
            image_shrink_datas_str: "W3siaW1hZ2VfdHlwZSI6MywiaW1hZ2Vfd2lkdGgiOjEwNzgsInNocmlua190eXBlIjozfSx7ImltYWdlX3R5cGUiOjQsImltYWdlX3dpZHRoIjo5OSwic2hyaW5rX3R5cGUiOjR9XQ==".to_string(),
            need_all_video_definition: false,
            need_mp4_align: false,
            screen_width_px: "1078".to_string(),
            source: 7,
            use_os_player: false,
            use_server_dns: false,
        },
        dr_scene: policy.scoped.then_some(policy.scene.as_str()),
        series_id: series_id.to_string(),
    };
    (path, payload)
}

pub(crate) fn detail_request_with_context(
    series_id: &str,
    policy: DetailRequestPolicy,
    context: SeriesMetaContext,
) -> Result<(&'static str, DetailPayload), serde_json::Error> {
    let (path, mut payload) = detail_request(series_id, policy);
    let biz = &mut payload.biz_param;
    if context.from_search {
        biz.caller_scene = Some("search");
    }
    if let Some(viewport) = context.viewport {
        biz.screen_width_px = viewport.screen_width_px.to_string();
        biz.image_shrink_datas_str = encode_detail_images(viewport)?;
    }
    Ok((path, payload))
}

#[derive(Debug, Clone, Serialize)]
pub struct PlayerModelBizParam {
    #[serde(rename = "detail_page_version")]
    pub detail_page_version: i64,
    #[serde(rename = "device_level")]
    pub device_level: i64,
    #[serde(rename = "disable_digg_stat")]
    pub disable_digg_stat: bool,
    #[serde(rename = "disable_video_relate_book")]
    pub disable_video_relate_book: bool,
    #[serde(rename = "need_all_video_definition")]
    pub need_all_video_definition: bool,
    #[serde(rename = "need_mp4_align")]
    pub need_mp4_align: bool,
    #[serde(rename = "use_os_player")]
    pub use_os_player: bool,
    #[serde(rename = "use_server_dns")]
    pub use_server_dns: bool,
    #[serde(
        rename = "use_server_dns_scene",
        skip_serializing_if = "Option::is_none"
    )]
    pub use_server_dns_scene: Option<&'static str>,
    #[serde(rename = "video_platform")]
    pub video_platform: i64,
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PlayerModelScene {
    Player,
    Preload,
}

impl PlayerModelScene {
    pub const fn path(self) -> &'static str {
        match self {
            Self::Player => PLAYER_MODEL_PATH,
            Self::Preload => PRELOAD_MODEL_PATH,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ModelRequestPolicy {
    pub scoped_batch: bool,
    pub grouped_ids: bool,
    pub request_all_definition: bool,
    pub request_mp4_align: bool,
    pub cold_start_dns: bool,
    pub model_wait: ModelWaitPolicy,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ModelWaitPolicy {
    pub timeout: Option<std::time::Duration>,
    pub homepage_next: bool,
    pub player_next: bool,
}

#[derive(Debug, Clone, Copy)]
pub enum ModelPrefetchEntrance {
    HomepageNext = 2,
    PlayerNext = 3,
}

impl Default for ModelRequestPolicy {
    fn default() -> Self {
        Self {
            scoped_batch: false,
            grouped_ids: false,
            request_all_definition: true,
            request_mp4_align: false,
            cold_start_dns: false,
            model_wait: ModelWaitPolicy::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct PlayerModelPayload {
    #[serde(rename = "biz_param")]
    pub biz_param: PlayerModelBizParam,
    #[serde(rename = "dr_scene", skip_serializing_if = "Option::is_none")]
    pub dr_scene: Option<PlayerModelScene>,
    #[serde(rename = "mixed_video_id_map", skip_serializing_if = "Option::is_none")]
    pub mixed_video_id_map: Option<BTreeMap<String, Vec<String>>>,
    #[serde(rename = "video_id", skip_serializing_if = "Option::is_none")]
    pub video_id: Option<String>,
}

/// 便携 V5 播放接口的 `biz_param`（字段取自官方移动端原始 JSON 请求）。
#[derive(Debug, Clone, Serialize)]
pub struct PortableModelBizParam {
    #[serde(rename = "detail_page_version")]
    pub detail_page_version: i64,
    #[serde(rename = "device_level")]
    pub device_level: i64,
    #[serde(rename = "disable_digg_stat")]
    pub disable_digg_stat: bool,
    #[serde(rename = "need_all_video_definition")]
    pub need_all_video_definition: bool,
    #[serde(rename = "need_mp4_align")]
    pub need_mp4_align: bool,
    #[serde(rename = "use_os_player")]
    pub use_os_player: bool,
    #[serde(rename = "use_server_dns")]
    pub use_server_dns: bool,
    #[serde(rename = "video_platform")]
    pub video_platform: i64,
}

/// 便携 V5 多模型请求体（单集与批量共用同一无场景路径）。
#[derive(Debug, Clone, Serialize)]
pub struct PortableModelPayload {
    #[serde(rename = "biz_param")]
    pub biz_param: PortableModelBizParam,
    #[serde(rename = "mixed_video_id_map")]
    pub mixed_video_id_map: BTreeMap<String, Vec<String>>,
}

/// 构造便携 V5 多模型请求体：按内容类型分组 `mixed_video_id_map`。
#[expect(
    dead_code,
    reason = "portable V5 request shape retained for protocol probes and regression tests"
)]
pub(crate) fn portable_model_payload(episodes: &[(i64, String)]) -> PortableModelPayload {
    let mut mixed_video_id_map = BTreeMap::<_, Vec<_>>::new();
    for (content_type, vid) in episodes {
        mixed_video_id_map
            .entry(content_type.to_string())
            .or_default()
            .push(vid.clone());
    }
    PortableModelPayload {
        biz_param: PortableModelBizParam {
            detail_page_version: 0,
            device_level: 3,
            disable_digg_stat: false,
            need_all_video_definition: true,
            need_mp4_align: false,
            use_os_player: false,
            use_server_dns: false,
            video_platform: 1024,
        },
        mixed_video_id_map,
    }
}

pub(crate) fn player_model_request(
    episodes: &[(i64, String)],
    scene: PlayerModelScene,
    policy: ModelRequestPolicy,
) -> (&'static str, PlayerModelPayload) {
    let path = if policy.scoped_batch {
        scene.path()
    } else {
        UNSCOPED_MODEL_PATH
    };
    let map = policy.grouped_ids.then(|| {
        let mut grouped = BTreeMap::<_, Vec<_>>::new();
        for (content_type, vid) in episodes {
            grouped
                .entry(content_type.to_string())
                .or_default()
                .push(vid.clone());
        }
        grouped
    });
    // CSV 只由无场景 RPC 从预取上下文拷入请求。
    let video_id = (!policy.scoped_batch && !policy.grouped_ids).then(|| {
        episodes
            .iter()
            .map(|(_, vid)| vid.as_str())
            .collect::<Vec<_>>()
            .join(",")
    });
    let payload = PlayerModelPayload {
        biz_param: player_model_biz_param(policy),
        dr_scene: policy.scoped_batch.then_some(scene),
        mixed_video_id_map: map,
        video_id,
    };
    (path, payload)
}

fn player_model_biz_param(policy: ModelRequestPolicy) -> PlayerModelBizParam {
    PlayerModelBizParam {
        detail_page_version: 0,
        device_level: 3,
        disable_digg_stat: false,
        disable_video_relate_book: false,
        need_all_video_definition: policy.request_all_definition,
        need_mp4_align: policy.request_mp4_align,
        use_os_player: false,
        use_server_dns: policy.cold_start_dns,
        use_server_dns_scene: policy.cold_start_dns.then_some("cold_start_stage"),
        video_platform: 1024,
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct SingleModelBizParam {
    #[serde(rename = "detail_page_version")]
    pub detail_page_version: i64,
    #[serde(rename = "device_level")]
    pub device_level: i64,
    #[serde(rename = "disable_digg_stat")]
    pub disable_digg_stat: bool,
    #[serde(rename = "disable_video_relate_book")]
    pub disable_video_relate_book: bool,
    #[serde(rename = "from_video_id")]
    pub from_video_id: String,
    #[serde(rename = "need_all_video_definition")]
    pub need_all_video_definition: bool,
    #[serde(rename = "need_mp4_align")]
    pub need_mp4_align: bool,
    #[serde(rename = "source")]
    pub source: i64,
    #[serde(rename = "use_os_player")]
    pub use_os_player: bool,
    #[serde(rename = "use_server_dns")]
    pub use_server_dns: bool,
    #[serde(
        rename = "use_server_dns_scene",
        skip_serializing_if = "Option::is_none"
    )]
    pub use_server_dns_scene: Option<&'static str>,
    #[serde(rename = "video_platform")]
    pub video_platform: i64,
    #[serde(rename = "video_id_type", skip_serializing_if = "Option::is_none")]
    pub video_id_type: Option<i64>,
}

/// 官方单集取流请求体（端点 [`SINGLE_MODEL_PATH`]）。
#[derive(Debug, Clone, Serialize)]
pub struct SingleModelPayload {
    #[serde(rename = "biz_param")]
    pub biz_param: SingleModelBizParam,
    #[serde(rename = "content_type", skip_serializing_if = "Option::is_none")]
    pub content_type: Option<i64>,
    #[serde(rename = "video_id")]
    pub video_id: String,
}

#[derive(Debug, Clone, Copy, Default)]
#[repr(i64)]
pub enum SingleModelSource {
    #[default]
    Player = 4,
    Feed = 9,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct SingleModelRequest<'a> {
    pub policy: ModelRequestPolicy,
    pub source: SingleModelSource,
    pub episode_metadata: Option<EpisodePlaybackMetadata>,
    pub from_video_id: Option<&'a str>,
    pub force_reload: bool,
}

pub(crate) fn single_model_payload(
    video_id: &str,
    content_type: i64,
    platform: i64,
    request: SingleModelRequest<'_>,
) -> SingleModelPayload {
    let policy = request.policy;
    SingleModelPayload {
        biz_param: SingleModelBizParam {
            detail_page_version: 0,
            device_level: 3,
            disable_digg_stat: false,
            disable_video_relate_book: false,
            from_video_id: request.from_video_id.unwrap_or_default().to_owned(),
            need_all_video_definition: policy.request_all_definition,
            need_mp4_align: policy.request_mp4_align,
            source: request.source as i64,
            use_os_player: request.force_reload,
            use_server_dns: policy.cold_start_dns,
            use_server_dns_scene: policy.cold_start_dns.then_some("cold_start_stage"),
            video_platform: platform,
            video_id_type: (!policy.grouped_ids).then_some(0),
        },
        content_type: policy.grouped_ids.then_some(content_type),
        video_id: video_id.to_string(),
    }
}

/// 详情页头部元信息 biz_param。
#[derive(Debug, Clone, Serialize)]
pub struct VideoDetailBizParam {
    #[serde(rename = "caller_scene")]
    pub caller_scene: &'static str,
    #[serde(rename = "detail_page_version")]
    pub detail_page_version: i64,
    #[serde(rename = "disable_digg_stat")]
    pub disable_digg_stat: bool,
    #[serde(rename = "disable_video_relate_book")]
    pub disable_video_relate_book: bool,
    #[serde(rename = "from_video_id")]
    pub from_video_id: String,
    #[serde(
        rename = "image_shrink_datas_str",
        skip_serializing_if = "Option::is_none"
    )]
    pub image_shrink_datas_str: Option<String>,
    #[serde(rename = "need_all_video_definition")]
    pub need_all_video_definition: bool,
    #[serde(rename = "need_mp4_align")]
    pub need_mp4_align: bool,
    /// ⚠️ 字符串形态（同 [`DetailBizParam::screen_width_px`]）。
    #[serde(rename = "screen_width_px")]
    pub screen_width_px: String,
    #[serde(rename = "source")]
    pub source: i64,
    #[serde(rename = "use_os_player")]
    pub use_os_player: bool,
    #[serde(rename = "use_server_dns")]
    pub use_server_dns: bool,
    #[serde(rename = "video_id_type")]
    pub video_id_type: i64,
}

/// 详情页头部元信息请求体。
#[derive(Debug, Clone, Serialize)]
pub struct VideoDetailPayload {
    #[serde(rename = "biz_param")]
    pub biz_param: VideoDetailBizParam,
    #[serde(rename = "series_id")]
    pub series_id: String,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct SeriesMetaContext {
    pub from_search: bool,
    pub viewport: Option<SeriesMetaViewport>,
}

#[derive(Debug, Clone, Copy)]
pub struct SeriesMetaViewport {
    pub screen_width_px: NonZeroU32,
    pub widget_width_px: NonZeroU32,
}

/// 构造详情页头部元信息请求体。
pub fn video_detail_payload(
    series_id: &str,
    disable_video_relate_book: bool,
) -> VideoDetailPayload {
    VideoDetailPayload {
        biz_param: VideoDetailBizParam {
            caller_scene: "single_col",
            detail_page_version: 1,
            disable_digg_stat: false,
            disable_video_relate_book,
            from_video_id: String::new(),
            image_shrink_datas_str: None,
            need_all_video_definition: false,
            need_mp4_align: false,
            screen_width_px: "1078".to_owned(),
            source: 4,
            use_os_player: false,
            use_server_dns: false,
            video_id_type: 1,
        },
        series_id: series_id.to_string(),
    }
}

pub(crate) fn video_detail_payload_with_context(
    series_id: &str,
    disable_video_relate_book: bool,
    context: SeriesMetaContext,
) -> Result<VideoDetailPayload, serde_json::Error> {
    let mut payload = video_detail_payload(series_id, disable_video_relate_book);
    let biz = &mut payload.biz_param;
    if context.from_search {
        biz.caller_scene = "search";
        biz.detail_page_version = 0;
    }
    if let Some(viewport) = context.viewport {
        biz.screen_width_px = viewport.screen_width_px.to_string();
        biz.image_shrink_datas_str = Some(encode_detail_images(viewport)?);
    }
    Ok(payload)
}

fn encode_detail_images(viewport: SeriesMetaViewport) -> Result<String, serde_json::Error> {
    #[derive(Serialize)]
    struct ImageShrinkData {
        #[serde(rename = "image_type")]
        image_type: u8,
        #[serde(rename = "image_width")]
        image_width: NonZeroU32,
        #[serde(rename = "shrink_type")]
        shrink_type: u8,
    }

    const SINGLE_COLUMN: u8 = 3;
    const WIDGET: u8 = 4;
    const BASE64_LINE_WIDTH: usize = 76;
    let json = serde_json::to_vec(&[
        ImageShrinkData {
            image_type: SINGLE_COLUMN,
            image_width: viewport.screen_width_px,
            shrink_type: SINGLE_COLUMN,
        },
        ImageShrinkData {
            image_type: WIDGET,
            image_width: viewport.widget_width_px,
            shrink_type: WIDGET,
        },
    ])?;
    let encoded = base64::engine::general_purpose::STANDARD.encode(json);
    let mut wrapped =
        String::with_capacity(encoded.len() + encoded.len().div_ceil(BASE64_LINE_WIDTH));
    for start in (0..encoded.len()).step_by(BASE64_LINE_WIDTH) {
        let end = (start + BASE64_LINE_WIDTH).min(encoded.len());
        wrapped.push_str(&encoded[start..end]);
        wrapped.push('\n');
    }
    Ok(wrapped)
}

#[cfg(test)]
mod tests {
    use super::{
        DetailRequestPolicy, DetailScene, ModelRequestPolicy, PlayerModelScene, SeriesMetaContext,
        SeriesMetaViewport, SingleModelRequest, SingleModelSource, detail_request,
        detail_request_with_context, player_model_request, portable_model_payload,
        single_model_payload, video_detail_payload_with_context,
    };
    use base64::{Engine, engine::general_purpose::STANDARD};
    use serde_json::{Value, json, to_value};

    #[test]
    fn detail_requests_send_scene_only_on_the_scoped_route() {
        let (path, request) = detail_request("first,second", DetailRequestPolicy::default());
        let request = to_value(request).expect("detail fixture");
        assert_eq!(path, "/novel/player/multi_video_detail/v1/");
        assert_eq!(request["series_id"], "first,second");
        assert!(request.get("dr_scene").is_none());
        assert_eq!(request["biz_param"]["disable_digg_stat"], false);
        assert_eq!(request["biz_param"]["disable_video_relate_book"], false);

        let (path, request) = detail_request(
            "first,second",
            DetailRequestPolicy {
                scoped: true,
                scene: DetailScene::Preload,
                disable_digg_stat: true,
                disable_video_relate_book: true,
            },
        );
        let request = to_value(request).expect("scoped detail fixture");
        assert_eq!(path, "/novel/player/multi_video_detail/preload/v1");
        assert_eq!(request["dr_scene"], "preload");
        assert_eq!(request["biz_param"]["disable_digg_stat"], true);
        assert_eq!(request["biz_param"]["disable_video_relate_book"], true);

        let (path, request) = detail_request(
            "first",
            DetailRequestPolicy {
                scoped: true,
                scene: DetailScene::Player,
                ..DetailRequestPolicy::default()
            },
        );
        let request = to_value(request).expect("player detail fixture");
        assert_eq!(path, "/novel/player/multi_video_detail/player/v1");
        assert_eq!(request["dr_scene"], "player");
    }

    #[test]
    fn search_detail_requests_send_measured_images_and_preserve_the_default_request() {
        let generic =
            video_detail_payload_with_context("series", false, SeriesMetaContext::default())
                .expect("default metadata request");
        let generic = to_value(generic).expect("serialized metadata request");
        assert_eq!(generic["biz_param"]["caller_scene"], "single_col");
        assert_eq!(generic["biz_param"]["detail_page_version"], 1);
        assert_eq!(generic["biz_param"]["screen_width_px"], "1078");
        assert!(generic["biz_param"].get("image_shrink_datas_str").is_none());

        let context = SeriesMetaContext {
            from_search: true,
            viewport: Some(SeriesMetaViewport {
                screen_width_px: 1280_u32.try_into().expect("screen width"),
                widget_width_px: 72_u32.try_into().expect("widget width"),
            }),
        };
        let search = video_detail_payload_with_context("series", true, context)
            .expect("search metadata request");
        let search = to_value(search).expect("serialized search request");
        let biz = &search["biz_param"];
        assert_eq!(biz["caller_scene"], "search");
        assert_eq!(biz["detail_page_version"], 0);
        assert_eq!(biz["source"], 4);
        assert_eq!(biz["video_id_type"], 1);
        assert_eq!(biz["disable_video_relate_book"], true);
        assert_eq!(biz["screen_width_px"], "1280");
        let wrapped = biz["image_shrink_datas_str"].as_str().expect("shrink data");
        assert!(wrapped.ends_with('\n'));
        assert_eq!(wrapped.lines().next().map(str::len), Some(76));
        let decoded = STANDARD
            .decode(wrapped.replace('\n', ""))
            .expect("base64 images");
        let images: Value = serde_json::from_slice(&decoded).expect("image sizing JSON");
        assert_eq!(
            images,
            json!([
                {"image_type": 3, "image_width": 1280, "shrink_type": 3},
                {"image_type": 4, "image_width": 72, "shrink_type": 4}
            ])
        );

        let (_, archive) =
            detail_request_with_context("series", DetailRequestPolicy::default(), context)
                .expect("search archive request");
        let archive = to_value(archive).expect("serialized search archive request");
        assert_eq!(archive["biz_param"]["caller_scene"], "search");
        assert_eq!(archive["biz_param"]["source"], 7);
        assert_eq!(archive["biz_param"]["screen_width_px"], "1280");
        assert_eq!(archive["biz_param"]["image_shrink_datas_str"], wrapped);

        let (_, default_archive) = detail_request("series", DetailRequestPolicy::default());
        let default_archive =
            to_value(default_archive).expect("serialized default archive request");
        assert!(default_archive["biz_param"].get("caller_scene").is_none());
        assert_eq!(default_archive["biz_param"]["screen_width_px"], "1078");
    }

    #[test]
    fn batch_model_uses_the_route_and_id_fields_selected_by_both_switches() {
        let episodes = [(1004, "first"), (1, "second"), (1004, "third")]
            .map(|(content_type, vid)| (content_type, vid.to_owned()));
        let grouped = json!({ "1": ["second"], "1004": ["first", "third"] });
        let cases = [
            (
                true,
                true,
                PlayerModelScene::Player,
                "/novel/player/multi_video_model/player/v1",
                json!({ "dr_scene": "player", "mixed_video_id_map": grouped }),
            ),
            (
                true,
                false,
                PlayerModelScene::Preload,
                "/novel/player/multi_video_model/preload/v1",
                json!({ "dr_scene": "preload" }),
            ),
            (
                false,
                true,
                PlayerModelScene::Player,
                "/novel/player/multi_video_model/v1/",
                json!({ "mixed_video_id_map": grouped }),
            ),
            (
                false,
                false,
                PlayerModelScene::Preload,
                "/novel/player/multi_video_model/v1/",
                json!({ "video_id": "first,second,third" }),
            ),
        ];
        for (scoped_batch, grouped_ids, scene, expected_path, expected_fields) in cases {
            let policy = ModelRequestPolicy {
                scoped_batch,
                grouped_ids,
                request_all_definition: false,
                request_mp4_align: true,
                ..ModelRequestPolicy::default()
            };
            let (path, payload) = player_model_request(&episodes, scene, policy);
            let mut body = to_value(payload).unwrap();
            let biz = body.as_object_mut().unwrap().remove("biz_param").unwrap();
            assert_eq!(path, expected_path);
            assert_eq!(
                body, expected_fields,
                "scoped={scoped_batch}, grouped={grouped_ids}"
            );
            assert_eq!(biz["need_all_video_definition"], false);
            assert_eq!(biz["need_mp4_align"], true);
        }
    }

    #[test]
    fn portable_model_payload_groups_ids_by_content_type_and_matches_single_shape() {
        let episodes = [(1004, "first"), (1, "second"), (1004, "third")]
            .map(|(content_type, vid)| (content_type, vid.to_owned()));
        let payload = to_value(portable_model_payload(&episodes)).unwrap();
        assert_eq!(
            payload,
            json!({
                "biz_param": {
                    "detail_page_version": 0,
                    "device_level": 3,
                    "disable_digg_stat": false,
                    "need_all_video_definition": true,
                    "need_mp4_align": false,
                    "use_os_player": false,
                    "use_server_dns": false,
                    "video_platform": 1024
                },
                "mixed_video_id_map": {
                    "1": ["second"],
                    "1004": ["first", "third"]
                }
            })
        );
    }

    #[test]
    fn grouped_single_model_serializes_content_type_and_reload_context() {
        let request = SingleModelRequest {
            policy: ModelRequestPolicy {
                grouped_ids: true,
                request_all_definition: false,
                request_mp4_align: true,
                cold_start_dns: true,
                ..ModelRequestPolicy::default()
            },
            source: SingleModelSource::Feed,
            episode_metadata: None,
            from_video_id: Some("previous"),
            force_reload: true,
        };
        let body = to_value(single_model_payload("current", 1004, 3, request)).unwrap();

        assert_eq!(body["video_id"], "current");
        assert_eq!(body["content_type"], 1004);
        let biz = &body["biz_param"];
        assert!(biz.get("video_id_type").is_none());
        assert_eq!(biz["from_video_id"], "previous");
        assert_eq!(biz["source"], 9);
        assert_eq!(biz["use_os_player"], true);
        assert_eq!(biz["need_all_video_definition"], false);
        assert_eq!(biz["need_mp4_align"], true);
        assert_eq!(biz["use_server_dns"], true);
        assert_eq!(biz["use_server_dns_scene"], "cold_start_stage");
    }

    #[test]
    fn ungrouped_single_model_serializes_nested_id_type_and_default_context() {
        let body = to_value(single_model_payload(
            "current",
            1004,
            3,
            SingleModelRequest::default(),
        ))
        .unwrap();

        assert_eq!(body["video_id"], "current");
        assert!(body.get("content_type").is_none());
        let biz = &body["biz_param"];
        assert_eq!(biz["video_id_type"], 0);
        assert_eq!(biz["from_video_id"], "");
        assert_eq!(biz["source"], 4);
        assert_eq!(biz["use_os_player"], false);
        assert_eq!(biz["need_all_video_definition"], true);
        assert_eq!(biz["need_mp4_align"], false);
        assert!(!biz["use_server_dns"].as_bool().unwrap());
        assert!(biz.get("use_server_dns_scene").is_none());
    }
}
