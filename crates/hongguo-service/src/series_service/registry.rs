//! 剧集档案持久化。

use crate::app_state::AppState;
use hongguo_common::model::{Episode, EpisodePlaybackMetadata, Series};
use hongguo_common::{AppError, AppResult};
use std::collections::BTreeMap;

pub async fn cached(state: &AppState, id: &str) -> AppResult<Option<Series>> {
    let store = state.store.clone();
    let id = id.to_owned();
    crate::runtime::spawn_blocking(move || store.series_by_id(&id))
        .await
        .map_err(|error| AppError::Internal(error.to_string()))?
}

/// 登记剧集并落库。
pub fn upsert_and_persist(state: &AppState, mut series: Series) -> AppResult<()> {
    if let Some(previous) = state.store.series_by_id(&series.series_id)? {
        merge_archive(&mut series, previous);
    }
    state.store.upsert_series(&series)
}

/// 播放前从官方重新解析的完整档案：上游可能下线或重排分集，播放映射以这次
/// 响应为准，不保留旧集数或旧序号，否则会继续请求已经失效的 VID。
pub(crate) fn replace_and_persist(state: &AppState, series: Series) -> AppResult<()> {
    state.store.upsert_series(&series)
}

/// A later lightweight or partial response must not erase an episode that was
/// already present in the archive. Incoming values remain authoritative for
/// matching episode numbers and for a changed `vid`.
fn merge_archive(series: &mut Series, previous: Series) {
    let preserve_highlight = series.episodes.len() == 1;
    let Series {
        episode_count: previous_count,
        highlight: previous_highlight,
        episodes: previous_episodes,
        ..
    } = previous;
    let mut episodes = previous_episodes
        .into_iter()
        .map(|episode| (episode.vid_index, episode))
        .collect::<BTreeMap<_, _>>();
    for incoming in std::mem::take(&mut series.episodes) {
        let episode = match episodes.remove(&incoming.vid_index) {
            Some(old) => merge_episode(old, incoming),
            None => incoming,
        };
        episodes.insert(episode.vid_index, episode);
    }
    series.episodes = episodes.into_values().collect();
    series.episode_count = series
        .episode_count
        .max(previous_count)
        .max(u32::try_from(series.episodes.len()).unwrap_or(u32::MAX));

    // The lightweight episode archive can omit the feed's creator/bottom bar.
    if preserve_highlight && let Some(previous) = previous_highlight {
        match series.highlight.as_mut() {
            None => series.highlight = Some(previous),
            Some(highlight) => {
                if highlight.author.is_empty() {
                    highlight.author = previous.author;
                }
                if highlight.related.is_none() {
                    highlight.related = previous.related;
                }
                if highlight.episode_number.is_none() {
                    highlight.episode_number = previous.episode_number;
                }
            }
        }
    }
}

fn merge_episode(previous: Episode, incoming: Episode) -> Episode {
    let same_vid = incoming.vid.is_empty() || incoming.vid == previous.vid;
    if !same_vid {
        return incoming;
    }
    let playback = match (incoming.playback, previous.playback) {
        (Some(current), Some(old)) => Some(EpisodePlaybackMetadata {
            content_type: current.content_type.or(old.content_type),
            video_platform: current.video_platform.or(old.video_platform),
            disable_play: current.disable_play,
        }),
        (Some(current), None) => Some(current),
        (None, Some(old)) => Some(old),
        (None, None) => None,
    };
    Episode {
        vid_index: incoming.vid_index,
        vid: if incoming.vid.is_empty() {
            previous.vid
        } else {
            incoming.vid
        },
        playback,
        title: if incoming.title.trim().is_empty() {
            previous.title
        } else {
            incoming.title
        },
        file_stem: if incoming.file_stem.is_empty() {
            previous.file_stem
        } else {
            incoming.file_stem
        },
        comment_count: if incoming.comment_count == 0 {
            previous.comment_count
        } else {
            incoming.comment_count
        },
        digg_count: if incoming.digg_count == 0 {
            previous.digg_count
        } else {
            incoming.digg_count
        },
        duration: if incoming.duration <= 0 {
            previous.duration
        } else {
            incoming.duration
        },
    }
}

#[cfg(test)]
mod tests {
    use super::merge_archive;
    use hongguo_common::model::{Episode, EpisodePlaybackMetadata, Series};

    fn episode(index: u32, vid: &str) -> Episode {
        Episode {
            vid_index: index,
            vid: vid.into(),
            ..Default::default()
        }
    }

    #[test]
    fn partial_refresh_keeps_a_missing_episode_and_the_known_total() {
        let mut previous = Series {
            series_id: "series".into(),
            episode_count: 3,
            episodes: vec![episode(1, "v1"), episode(2, "v2"), episode(3, "v3")],
            ..Default::default()
        };
        previous.episodes[0].title = "旧标题".into();
        let mut incoming = Series {
            series_id: "series".into(),
            episode_count: 2,
            episodes: vec![episode(1, "v1"), episode(3, "v3")],
            ..Default::default()
        };
        incoming.episodes[0].title = "新标题".into();

        merge_archive(&mut incoming, previous);

        assert_eq!(
            incoming
                .episodes
                .iter()
                .map(|episode| episode.vid_index)
                .collect::<Vec<_>>(),
            vec![1, 2, 3]
        );
        assert_eq!(incoming.episodes[0].title, "新标题");
        assert_eq!(incoming.episodes[1].vid, "v2");
        assert_eq!(incoming.episode_count, 3);
    }

    #[test]
    fn matching_vid_fills_missing_metadata_but_a_replaced_vid_stays_clean() {
        let previous = Series {
            series_id: "series".into(),
            episode_count: 1,
            episodes: vec![Episode {
                vid_index: 1,
                vid: "old-vid".into(),
                playback: Some(EpisodePlaybackMetadata {
                    content_type: Some(1004),
                    video_platform: Some(3),
                    disable_play: false,
                }),
                title: "旧分集名".into(),
                file_stem: "old-file".into(),
                comment_count: 12,
                digg_count: 34,
                duration: 95,
            }],
            ..Default::default()
        };
        let mut partial = Series {
            series_id: "series".into(),
            episode_count: 1,
            episodes: vec![Episode {
                vid_index: 1,
                vid: "old-vid".into(),
                playback: Some(EpisodePlaybackMetadata {
                    disable_play: true,
                    ..Default::default()
                }),
                ..Default::default()
            }],
            ..Default::default()
        };
        merge_archive(&mut partial, previous.clone());
        let merged = &partial.episodes[0];
        assert_eq!(merged.title, "旧分集名");
        assert_eq!(merged.file_stem, "old-file");
        assert_eq!(
            (merged.comment_count, merged.digg_count, merged.duration),
            (12, 34, 95)
        );
        let playback = merged.playback.expect("merged playback metadata");
        assert_eq!(playback.content_type, Some(1004));
        assert_eq!(playback.video_platform, Some(3));
        assert!(playback.disable_play);

        let mut replaced = Series {
            series_id: "series".into(),
            episode_count: 1,
            episodes: vec![Episode {
                vid_index: 1,
                vid: "new-vid".into(),
                title: "新分集名".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        merge_archive(&mut replaced, previous);
        let merged = &replaced.episodes[0];
        assert_eq!(merged.vid, "new-vid");
        assert_eq!(merged.title, "新分集名");
        assert!(merged.playback.is_none());
        assert!(merged.file_stem.is_empty());
    }
}
