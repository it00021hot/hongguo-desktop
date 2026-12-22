//! 预约接口（列表 + 预约/取消预约）。列表与上新日历共用
//! `GET /reading/user/subscribe/list/v1/`（预约 tab_type=13）；
//! 路径常量与响应解析归 calendar 域。

use serde::Serialize;
use serde_json::Value;

use super::calendar::{CalendarPage, SUBSCRIBE_LIST_PATH, parse_calendar};
use super::client::{ApiEnv, api_call_reading};
use super::danmaku::LQ_API_ORIGIN;
use super::discover::check_code;
use hongguo_common::{
    AppError, AppResult,
    utils::json::{check_code_rejected, int_field},
};

/// 预约 / 取消预约端点：`POST`，body 为 **gzip 压缩的 JSON**
///（`op_type` 1 预约 / 2 取消），reading 轻签名、**必须带登录 cookie**；响应 `code==0` 即成功。
pub const SUBSCRIBE_OP_PATH: &str = "/reading/bookapi/search/uncover_subscribe/v";
const SUBSCRIBE_DELETE_PATH: &str = "/reading/user/subscribe/delete/v";
const MY_SUBSCRIBED_CLIENT: i32 = 13;
/// 单季预约的 `item_type`（官方 `SearchUncoverSubscribeRequest.item_type`）。
pub const ITEM_TYPE_SEASON: i32 = 1;
/// 整季预约的 `item_type`（官方确认框后对同一端点发第二次请求时固定为 18）。
pub const ITEM_TYPE_SERIES: i32 = 18;
/// 单季/整季预约共用的 `shark_param`（埋点上下文，官方原样字节对齐）。
#[derive(Clone, Copy, Debug, Serialize)]
struct SubscribeSharkParam {
    enter_from: &'static str,
    page_list: &'static str,
    previous_page: &'static str,
}

const SUBSCRIBE_SHARK_PARAM: SubscribeSharkParam = SubscribeSharkParam {
    enter_from: "BulletActivity",
    page_list: "MainFragmentActivity,BulletActivity",
    previous_page: "MainFragmentActivity",
};

#[derive(Serialize)]
struct UncoverSubscribePayload {
    item_id: i64,
    item_type: i32,
    op_type: i32,
    shark_param: SubscribeSharkParam,
    wish_list_all_del: i32,
}

/// 预约列表拉全（串行翻页，只给「需要全集做成员判定」的消费方用；预约页走 [`fetch_reservations_page`] 懒翻页）。
/// **session_id 绝不能自造常量**（服务端按它快照会话，操作后重读命中操作前缓存）；角标计数按拉全条数兜底（响应 total 部分形态缺失）。
pub async fn fetch_reservations(is_online: bool, env: &ApiEnv) -> AppResult<CalendarPage> {
    let mut merged = fetch_reservations_page(is_online, 0, None, env).await?;
    let server_total = if is_online {
        merged.online_total
    } else {
        merged.offline_total
    };
    // 翻页拉全；上限 20 页防空转，空页即止；续页 session_id 用首页响应下发的值
    let mut session_id = merged.session_id.clone();
    // 分页异常防线：offset 不前进即止；series_id 去重（重复页不撑大角标计数）
    let mut seen: std::collections::HashSet<String> =
        merged.items.iter().map(|i| i.series_id.clone()).collect();
    for _ in 0..19 {
        if !merged.has_more || merged.next_offset <= 0 {
            break;
        }
        let sid = Some(session_id.clone()).filter(|s| !s.is_empty());
        let next =
            fetch_reservations_page(is_online, merged.next_offset, sid.as_deref(), env).await?;
        if next.items.is_empty() || next.next_offset <= merged.next_offset {
            break;
        }
        if session_id.is_empty() {
            session_id = next.session_id.clone();
        }
        merged.items.extend(
            next.items
                .into_iter()
                .filter(|i| seen.insert(i.series_id.clone())),
        );
        merged.has_more = next.has_more;
        merged.next_offset = next.next_offset;
    }
    Ok(finalize_reservations(merged, is_online, server_total))
}

/// 拉全收尾：角标计数用服务端 total（>0 时），缺失（0）则按全量条数
/// 兜底；翻页在拉全后终结，has_more/next_offset 复位。
fn finalize_reservations(
    mut page: CalendarPage,
    is_online: bool,
    server_total: i64,
) -> CalendarPage {
    let count = if server_total > 0 {
        server_total
    } else {
        page.items.len() as i64
    };
    if is_online {
        page.online_total = count;
    } else {
        page.offline_total = count;
    }
    page.has_more = false;
    page.next_offset = 0;
    page
}

/// 拉一页预约列表（tab_type=13 形态，每页 20 条）——预约页入口，单页即回。
/// `session_id`：None = 首页（列表请求从不自带）；Some = 翻页续传首页响应下发的值，绝不能传自造常量。
pub async fn fetch_reservations_page(
    is_online: bool,
    offset: i64,
    session_id: Option<&str>,
    env: &ApiEnv,
) -> AppResult<CalendarPage> {
    let response = fetch_reservation_wire(is_online, offset, session_id, env).await?;
    check_code(&response)?;
    parse_calendar(response.get("data"))
}

async fn fetch_reservation_wire(
    is_online: bool,
    offset: i64,
    session_id: Option<&str>,
    env: &ApiEnv,
) -> AppResult<Value> {
    let mut q: Vec<(String, String)> = vec![
        (
            "is_online".into(),
            if is_online { "true" } else { "false" }.into(),
        ),
        ("limit".into(), "20".into()),
        ("offset".into(), offset.to_string()),
        ("subscribe_offset".into(), "0".into()),
        ("subscribe_order_type".into(), "0".into()),
        ("swipe_type".into(), "0".into()),
        ("tab_type".into(), "13".into()),
        ("need_calendar_schema".into(), "false".into()),
    ];
    if let Some(sid) = session_id {
        q.push(("session_id".into(), sid.to_string()));
    }
    let bytes = api_call_reading(LQ_API_ORIGIN, SUBSCRIBE_LIST_PATH, None, &q, env).await?;
    serde_json::from_slice(&bytes).map_err(|e| AppError::Rejected(format!("解析预约列表失败: {e}")))
}

/// Mutation verification must never interpret a partial or malformed result as absence.
pub async fn fetch_reservations_for_verification(
    online: bool,
    env: &ApiEnv,
) -> AppResult<Vec<super::calendar::CalendarItem>> {
    let total_field = if online {
        "online_total_count"
    } else {
        "offline_total_count"
    };
    let mut items = Vec::new();
    let mut expected_total = None;
    let mut seen = std::collections::HashSet::new();
    let mut offset = 0;
    let mut session = String::new();
    for _ in 0..20 {
        let response = fetch_reservation_wire(
            online,
            offset,
            (!session.is_empty()).then_some(session.as_str()),
            env,
        )
        .await?;
        check_code_rejected(&response, "读取预约列表")?;
        let data = response
            .get("data")
            .ok_or_else(|| verification_error(online, "missing data"))?;
        let total = data
            .get(total_field)
            .map(|total| {
                total
                    .as_i64()
                    .filter(|total| *total >= 0)
                    .ok_or_else(|| verification_error(online, "invalid total"))
            })
            .transpose()?;
        if expected_total.is_none() {
            expected_total = total;
        }
        if total.is_some() && total != expected_total {
            return Err(verification_error(
                online,
                "total changed during pagination",
            ));
        }
        let has_more = data.get("has_more").and_then(Value::as_bool);
        let raw_count = match data.get("subscribe_items") {
            Some(Value::Array(items)) => items.len(),
            None | Some(Value::Null) if total == Some(0) && has_more != Some(true) => 0,
            _ => return Err(verification_error(online, "missing subscribe_items")),
        };
        let page = parse_calendar(Some(data))?;
        if page.items.len() != raw_count {
            return Err(verification_error(online, "unparsed reservation rows"));
        }
        for item in page.items {
            if !seen.insert(
                item.reservation_item_id
                    .clone()
                    .unwrap_or_else(|| item.series_id.clone()),
            ) {
                return Err(verification_error(online, "duplicate reservation rows"));
            }
            items.push(item);
        }
        let has_more = has_more
            .or_else(|| {
                expected_total
                    .filter(|total| *total == items.len() as i64)
                    .map(|_| false)
            })
            .ok_or_else(|| verification_error(online, "indeterminate pagination"))?;
        if !has_more {
            if expected_total.is_some_and(|total| total != items.len() as i64) {
                return Err(verification_error(
                    online,
                    "reservation count does not match",
                ));
            }
            return Ok(items);
        }
        if page.next_offset <= offset || raw_count == 0 {
            return Err(verification_error(online, "pagination stopped advancing"));
        }
        if session.is_empty() {
            session = page.session_id;
        }
        offset = page.next_offset;
    }
    Err(verification_error(
        online,
        "maximum verification pages reached",
    ))
}

fn verification_error(online: bool, reason: &str) -> AppError {
    AppError::ReservationVerification(format!("online={online}: {reason}"))
}

/// `subscribe_series_album_detail[item_id]` 条目（官方响应模型
/// `SearchUncoverSubscribeResponse.subscribe_series_album_detail`，键为 item_id 字符串）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeriesAlbumDetail {
    /// `RelatedAlbumID`：去首尾空白后非空才保留；缺失、空白或非字符串为 `None`。
    pub related_album_id: Option<String>,
    /// `SeasonIndex`：缺失/非数为 0；官方仅 `> 0` 当作有效季号。
    pub season_index: i64,
}

impl SeriesAlbumDetail {
    /// 可发往整季预约请求的 `item_id`：`RelatedAlbumID` 须为正整数。
    pub fn related_item_id(&self) -> Option<i64> {
        self.related_album_id
            .as_deref()
            .and_then(|raw| parse_related_album_id(raw).ok())
    }

    /// 官方弹窗展示的季号：仅 `SeasonIndex > 0` 且在 `u32` 范围内。
    pub fn season_number(&self) -> Option<u32> {
        u32::try_from(self.season_index).ok().filter(|no| *no > 0)
    }
}

/// 单次 `uncover_subscribe` 成功响应的解析结果（`code==0` 之后）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubscribeOutcome {
    /// `subscribe_series_album_detail[item_id]` 条目；未命中为 `None`。
    pub series_album_detail: Option<SeriesAlbumDetail>,
}

fn parse_subscribe_outcome(response: &Value, item_id: i64) -> SubscribeOutcome {
    let key = item_id.to_string();
    let detail = response
        .get("subscribe_series_album_detail")
        .and_then(Value::as_object)
        .and_then(|details| details.get(&key))
        .filter(|entry| entry.is_object())
        .map(|entry| {
            let related_album_id = entry
                .get("RelatedAlbumID")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|raw| !raw.is_empty())
                .map(str::to_owned);
            SeriesAlbumDetail {
                related_album_id,
                season_index: int_field(entry, "SeasonIndex"),
            }
        });
    SubscribeOutcome {
        series_album_detail: detail,
    }
}

/// 校验整季二次请求的 `RelatedAlbumID`：去空白后须全为 ASCII 数字且解析为正整数。
pub fn parse_related_album_id(raw: &str) -> AppResult<i64> {
    let trimmed = raw.trim();
    let invalid = || AppError::InvalidArgs("整季预约标识无效".into());
    if trimmed.is_empty() || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return Err(invalid());
    }
    trimmed
        .parse::<i64>()
        .ok()
        .filter(|id| *id > 0)
        .ok_or_else(invalid)
}

fn parse_series_id(series_id: &str) -> AppResult<i64> {
    series_id
        .parse()
        .ok()
        .filter(|id| *id > 0)
        .ok_or_else(|| AppError::InvalidArgs("预约剧集标识无效".into()))
}

fn subscribe_payload(item_id: i64, item_type: i32, op_type: i32) -> AppResult<Vec<u8>> {
    let payload = UncoverSubscribePayload {
        item_id,
        item_type,
        op_type,
        shark_param: SUBSCRIBE_SHARK_PARAM,
        wish_list_all_del: 0,
    };
    serde_json::to_vec(&payload).map_err(|e| AppError::Internal(format!("构造预约请求失败: {e}")))
}

async fn send_uncover_subscribe(
    item_id: i64,
    item_type: i32,
    op_type: i32,
    action: &str,
    env: &ApiEnv,
) -> AppResult<Value> {
    let raw = subscribe_payload(item_id, item_type, op_type)?;
    let bytes = api_call_reading(LQ_API_ORIGIN, SUBSCRIBE_OP_PATH, Some(raw), &[], env).await?;
    let value: Value = serde_json::from_slice(&bytes)
        .map_err(|e| AppError::Rejected(format!("解析预约响应失败: {e}")))?;
    check_code_rejected(&value, action)?;
    Ok(value)
}

/// 预约（`reserve=true`）或取消预约（`reserve=false`）一部短剧（单季 `item_type=1`），
/// 并解析响应里的 `subscribe_series_album_detail[item_id]`（整季确认/取消提示用）。
/// 需要登录环境（env 带 sessionid cookie），匿名调用会被服务端静默拒绝。
pub async fn subscribe_series(
    series_id: &str,
    reserve: bool,
    env: &ApiEnv,
) -> AppResult<SubscribeOutcome> {
    let item_id = parse_series_id(series_id)?;
    let op_type = if reserve { 1 } else { 2 };
    let action = if reserve { "预约" } else { "取消预约" };
    let response = send_uncover_subscribe(item_id, ITEM_TYPE_SEASON, op_type, action, env).await?;
    Ok(parse_subscribe_outcome(&response, item_id))
}

/// 预约整季：官方在用户确认「为你预约该系列全部季」后向同一 `uncover_subscribe`
/// 端点发第二次请求（`item_id = RelatedAlbumID`、`item_type=18`、`op_type=1`、
/// `wish_list_all_del=0`）。`RelatedAlbumID` 非正整数直接拒绝，不发 `item_id=0` 请求。
pub async fn subscribe_whole_series(related_album_id: &str, env: &ApiEnv) -> AppResult<()> {
    let item_id = parse_related_album_id(related_album_id)?;
    send_uncover_subscribe(item_id, ITEM_TYPE_SERIES, 1, "预约整季", env).await?;
    Ok(())
}

/// 预约（`reserve=true`）或取消预约一部短剧，兼容只要成功/失败的调用方；
/// 需要整季确认信息的调用方用 [`subscribe_series`]。
pub async fn reserve_series(series_id: &str, reserve: bool, env: &ApiEnv) -> AppResult<()> {
    subscribe_series(series_id, reserve, env).await.map(|_| ())
}

#[derive(serde::Serialize)]
struct DeleteSelection<'a> {
    item_id: &'a [String],
    not_del_item_id: &'a [String],
    all_select: bool,
    is_online: bool,
    tab_type: i32,
}

pub async fn delete_selected(item_ids: &[String], online: bool, env: &ApiEnv) -> AppResult<()> {
    if item_ids.is_empty() {
        return Ok(());
    }
    if item_ids.iter().any(|id| {
        id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) || id.bytes().all(|b| b == b'0')
    }) {
        return Err(AppError::InvalidArgs("预约条目标识无效".into()));
    }
    let payload = DeleteSelection {
        item_id: item_ids,
        not_del_item_id: &[],
        all_select: false,
        is_online: online,
        tab_type: MY_SUBSCRIBED_CLIENT,
    };
    let raw = serde_json::to_vec(&payload)
        .map_err(|e| AppError::Internal(format!("构造批量取消预约请求失败: {e}")))?;
    let bytes = api_call_reading(LQ_API_ORIGIN, SUBSCRIBE_DELETE_PATH, Some(raw), &[], env).await?;
    let value: Value = serde_json::from_slice(&bytes)
        .map_err(|e| AppError::Rejected(format!("解析批量取消预约响应失败: {e}")))?;
    check_code_rejected(&value, "批量取消预约")
}

pub(crate) mod selectors;
mod upcoming;

pub use selectors::{SelectorId, SelectorOption, SelectorRow, SelectorSelection};

pub use upcoming::{
    UpcomingAudience, UpcomingFilters, UpcomingItem, UpcomingPage, fetch_upcoming,
    fetch_upcoming_panel,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batch_delete_keeps_the_exact_record_ids_as_strings_for_each_tab() {
        let ids = ["7708022468123839512".into(), "7708022468270623768".into()];
        for is_online in [false, true] {
            let request = serde_json::to_value(DeleteSelection {
                item_id: &ids,
                not_del_item_id: &[],
                all_select: false,
                is_online,
                tab_type: MY_SUBSCRIBED_CLIENT,
            })
            .unwrap();
            assert_eq!(
                request,
                serde_json::json!({
                    "item_id": ids,
                    "not_del_item_id": [],
                    "all_select": false,
                    "is_online": is_online,
                    "tab_type": 13,
                })
            );
        }
    }

    const ITEM_ID: i64 = 7708022468123839512;
    const RELATED_ID: &str = "7708022468123839513";

    fn response_with_detail(detail: Value) -> Value {
        let mut details = serde_json::Map::new();
        details.insert(ITEM_ID.to_string(), detail);
        serde_json::json!({
            "code": 0,
            "subscribe_series_album_detail": Value::Object(details),
        })
    }

    #[test]
    fn single_season_payload_keeps_the_existing_wire_bytes() {
        let reserve = subscribe_payload(ITEM_ID, ITEM_TYPE_SEASON, 1).unwrap();
        assert_eq!(
            String::from_utf8(reserve).unwrap(),
            concat!(
                r#"{"item_id":7708022468123839512,"item_type":1,"op_type":1,"#,
                r#""shark_param":{"enter_from":"BulletActivity","#,
                r#""page_list":"MainFragmentActivity,BulletActivity","#,
                r#""previous_page":"MainFragmentActivity"},"wish_list_all_del":0}"#
            )
        );
        let cancel: Value =
            serde_json::from_slice(&subscribe_payload(ITEM_ID, ITEM_TYPE_SEASON, 2).unwrap())
                .unwrap();
        assert_eq!(cancel["op_type"], 2);
        assert_eq!(cancel["item_type"], 1);
    }

    #[test]
    fn whole_series_payload_uses_item_type_18_and_the_same_shark_param() {
        let payload = subscribe_payload(7708022468123839513, ITEM_TYPE_SERIES, 1).unwrap();
        assert_eq!(
            String::from_utf8(payload).unwrap(),
            concat!(
                r#"{"item_id":7708022468123839513,"item_type":18,"op_type":1,"#,
                r#""shark_param":{"enter_from":"BulletActivity","#,
                r#""page_list":"MainFragmentActivity,BulletActivity","#,
                r#""previous_page":"MainFragmentActivity"},"wish_list_all_del":0}"#
            )
        );
    }

    #[test]
    fn subscribe_outcome_reads_detail_by_item_id_string() {
        let response = response_with_detail(serde_json::json!({
            "RelatedAlbumID": RELATED_ID,
            "SeasonIndex": 2,
        }));
        let outcome = parse_subscribe_outcome(&response, ITEM_ID);
        let detail = outcome.series_album_detail.expect("detail");
        assert_eq!(detail.related_album_id.as_deref(), Some(RELATED_ID));
        assert_eq!(detail.related_item_id(), Some(7708022468123839513));
        assert_eq!(detail.season_index, 2);
        assert_eq!(detail.season_number(), Some(2));
        assert!(
            parse_subscribe_outcome(&response, 1)
                .series_album_detail
                .is_none()
        );
    }

    #[test]
    fn subscribe_outcome_handles_missing_or_malformed_details() {
        for response in [
            serde_json::json!({"code": 0}),
            serde_json::json!({"code": 0, "subscribe_series_album_detail": null}),
            serde_json::json!({"code": 0, "subscribe_series_album_detail": []}),
            serde_json::json!({
                "code": 0,
                "subscribe_series_album_detail": {"1": {"RelatedAlbumID": RELATED_ID}},
            }),
            response_with_detail(Value::Null),
        ] {
            assert!(
                parse_subscribe_outcome(&response, ITEM_ID)
                    .series_album_detail
                    .is_none()
            );
        }
    }

    #[test]
    fn subscribe_outcome_marks_unusable_related_album_ids_and_season_bounds() {
        for raw in [
            Value::Null,
            serde_json::json!(""),
            serde_json::json!("   "),
            serde_json::json!(123),
        ] {
            let detail = parse_subscribe_outcome(
                &response_with_detail(serde_json::json!({
                    "RelatedAlbumID": raw,
                    "SeasonIndex": 0,
                })),
                ITEM_ID,
            )
            .series_album_detail
            .expect("detail");
            assert_eq!(detail.related_album_id, None);
            assert_eq!(detail.related_item_id(), None);
            assert_eq!(detail.season_number(), None);
        }
        for raw in ["abc", "0", "-1", "12x", "1.5", "9223372036854775808"] {
            let detail = parse_subscribe_outcome(
                &response_with_detail(serde_json::json!({
                    "RelatedAlbumID": raw,
                    "SeasonIndex": 3,
                })),
                ITEM_ID,
            )
            .series_album_detail
            .expect("detail");
            assert_eq!(detail.related_album_id.as_deref(), Some(raw));
            assert_eq!(detail.related_item_id(), None);
            assert_eq!(detail.season_number(), Some(3));
        }
        let detail = parse_subscribe_outcome(
            &response_with_detail(serde_json::json!({
                "RelatedAlbumID": format!(" {RELATED_ID} "),
                "SeasonIndex": "4",
            })),
            ITEM_ID,
        )
        .series_album_detail
        .expect("detail");
        assert_eq!(detail.related_album_id.as_deref(), Some(RELATED_ID));
        assert_eq!(detail.related_item_id(), Some(7708022468123839513));
        assert_eq!(detail.season_number(), Some(4));
        for season in [
            serde_json::json!(-2),
            serde_json::json!(0),
            serde_json::json!("bad"),
        ] {
            let detail = parse_subscribe_outcome(
                &response_with_detail(serde_json::json!({
                    "RelatedAlbumID": RELATED_ID,
                    "SeasonIndex": season,
                })),
                ITEM_ID,
            )
            .series_album_detail
            .expect("detail");
            assert_eq!(detail.season_number(), None);
        }
    }

    #[test]
    fn related_album_id_validation_rejects_blank_and_non_positive_values() {
        assert_eq!(
            parse_related_album_id(RELATED_ID).unwrap(),
            7708022468123839513
        );
        assert_eq!(
            parse_related_album_id(&format!(" {RELATED_ID} ")).unwrap(),
            7708022468123839513
        );
        for raw in [
            "",
            "   ",
            "0",
            "000",
            "-1",
            "abc",
            "12x",
            "1.5",
            "+1",
            "9223372036854775808",
        ] {
            assert!(
                matches!(parse_related_album_id(raw), Err(AppError::InvalidArgs(_))),
                "{raw}"
            );
        }
    }
}
