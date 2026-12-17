/// Card data available before resolving a series, including known upcoming releases.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct DetailPrefill {
    pub series_id: String,
    pub title: String,
    pub cover: String,
    pub tags: Vec<String>,
    pub desc: String,
    pub(super) from_search: bool,
    /// 来源页显式上线态（二态：`false` = 未上线/无已确认显式态，按未上线处理）。
    /// 元信息请求失败时作为兜底 `SeriesMeta.is_online`；元信息成功时以解析结果为准。
    pub(super) is_online: bool,
}

impl DetailPrefill {
    pub(crate) fn from_suggestion(item: &hongguo_service::contracts::search::SuggestItem) -> Self {
        Self {
            series_id: item.series_id.clone(),
            title: item.word.clone(),
            cover: item.cover.clone(),
            desc: item.abstract_text.clone(),
            ..Default::default()
        }
    }

    pub(crate) fn from_rank(item: &hongguo_service::contracts::rank::RankItem) -> Self {
        Self {
            series_id: item.series_id.clone(),
            title: item.title.clone(),
            cover: item.cover.clone(),
            tags: item.tags.clone(),
            desc: item.description.clone(),
            from_search: false,
            is_online: !item.upcoming,
        }
    }

    pub(crate) fn from_search_result(item: &hongguo_service::contracts::rank::RankItem) -> Self {
        Self {
            from_search: true,
            ..Self::from_rank(item)
        }
    }

    pub(crate) fn from_work(item: &hongguo_service::contracts::danmaku::CreatorWork) -> Self {
        Self {
            series_id: item.series_id.clone(),
            title: item.title.clone(),
            cover: item.cover.clone(),
            tags: item.tags.clone(),
            desc: item.intro.clone(),
            from_search: false,
            // 创作者作品无已确认上线态，按未上线处理。
            is_online: false,
        }
    }
    pub(crate) fn from_calendar(item: &hongguo_service::contracts::calendar::CalendarItem) -> Self {
        Self {
            series_id: item.series_id.clone(),
            title: item.title.clone(),
            cover: item.cover.clone(),
            tags: item.rec_tags.clone(),
            desc: item.description.clone(),
            from_search: false,
            is_online: item.is_online,
        }
    }
    pub(crate) fn from_related(item: &hongguo_service::contracts::detail::RelatedItem) -> Self {
        Self {
            series_id: item.series_id.clone(),
            title: item.title.clone(),
            cover: item.cover.clone(),
            tags: item
                .tag
                .split(',')
                .filter(|tag| !tag.is_empty())
                .map(str::to_owned)
                .collect(),
            desc: item.video_desc.clone(),
            from_search: false,
            is_online: item.episode_cnt > 0,
        }
    }
    pub(super) fn from_metadata(meta: &hongguo_service::contracts::detail::SeriesMeta) -> Self {
        Self {
            series_id: meta.series_id.clone(),
            title: meta.title.clone(),
            cover: meta.cover.clone(),
            tags: meta.tags.clone(),
            desc: meta.intro.clone(),
            from_search: false,
            is_online: meta.is_online,
        }
    }
    pub(super) fn series(&self) -> hongguo_common::model::Series {
        hongguo_common::model::Series {
            series_id: self.series_id.clone(),
            title: self.title.clone(),
            cover: self.cover.clone(),
            tags: self.tags.clone(),
            ..Default::default()
        }
    }

    pub(super) fn metadata(&self) -> hongguo_service::contracts::detail::SeriesMeta {
        hongguo_service::contracts::detail::SeriesMeta {
            series_id: self.series_id.clone(),
            title: self.title.clone(),
            cover: self.cover.clone(),
            tags: self.tags.clone(),
            intro: self.desc.clone(),
            series_status: 1,
            is_online: self.is_online,
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::DetailPrefill;
    use hongguo_service::contracts::{
        calendar::CalendarItem, danmaku::CreatorWork, detail::RelatedItem, rank::RankItem,
        search::SuggestItem,
    };

    #[test]
    fn calendar_prefill_carries_explicit_online_state() {
        let upcoming = CalendarItem {
            is_online: false,
            ..Default::default()
        };
        let online = CalendarItem {
            is_online: true,
            ..Default::default()
        };
        assert!(!DetailPrefill::from_calendar(&upcoming).is_online);
        assert!(!DetailPrefill::from_calendar(&upcoming).metadata().is_online);
        assert!(DetailPrefill::from_calendar(&online).is_online);
        assert!(DetailPrefill::from_calendar(&online).metadata().is_online);
    }

    #[test]
    fn rank_prefill_is_online_unless_marked_upcoming() {
        let online = RankItem {
            upcoming: false,
            ..Default::default()
        };
        let upcoming = RankItem {
            upcoming: true,
            ..Default::default()
        };
        assert!(DetailPrefill::from_rank(&online).is_online);
        assert!(!DetailPrefill::from_rank(&upcoming).is_online);
        assert!(DetailPrefill::from_search_result(&online).is_online);
        assert!(!DetailPrefill::from_search_result(&upcoming).is_online);
    }

    #[test]
    fn related_prefill_is_online_only_with_episodes() {
        let online = RelatedItem {
            episode_cnt: 12,
            ..Default::default()
        };
        let upcoming = RelatedItem {
            episode_cnt: 0,
            ..Default::default()
        };
        assert!(DetailPrefill::from_related(&online).is_online);
        assert!(!DetailPrefill::from_related(&upcoming).is_online);
    }

    #[test]
    fn prefill_without_confirmed_state_defaults_to_upcoming() {
        let suggestion = SuggestItem::default();
        let work = CreatorWork::default();
        assert!(!DetailPrefill::from_suggestion(&suggestion).is_online);
        assert!(!DetailPrefill::from_work(&work).is_online);
        assert!(!DetailPrefill::default().is_online);
        assert!(!DetailPrefill::default().metadata().is_online);
    }
}
