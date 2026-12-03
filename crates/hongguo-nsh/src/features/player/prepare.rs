use super::local_video::{FileInfo, file_name};
use crate::{bootstrap::Session, media::MediaLease};
use hongguo_common::{
    AppError, AppResult,
    model::{DownloadTask, LocalHistoryItem, PlayRequest, Series, VideoDefinition},
};
pub(super) use hongguo_service::play_service::local::{PlaybackIntent, PlaybackOrigin};
use std::{path::PathBuf, sync::Arc, time::Instant};

#[derive(Clone)]
pub(super) struct Playback {
    /// Shared so silent handoff can keep the outgoing lease alive until the next first frame.
    pub(super) lease: Arc<MediaLease>,
    pub(super) segmented: Option<super::renderer::Segmented>,
    pub(super) resume_at: f64,
    pub(super) item: Item,
    pub(super) next_episode: Option<u32>,
    pub(super) definitions: Vec<VideoDefinition>,
    pub(super) expected_duration: Option<f64>,
    pub(super) active_definition: u32,
    pub(super) automatic_definition: bool,
    pub(super) online: bool,
    pub(super) episode_indices: Vec<u32>,
    pub(super) highlight: Option<hongguo_common::model::Highlight>,
}

#[derive(Clone)]
pub(super) enum Item {
    Episode(Box<Episode>),
    File(FileInfo),
}

#[derive(Clone)]
pub(super) struct Episode {
    history: LocalHistoryItem,
    social: super::interaction::Target,
}

impl Playback {
    pub(super) fn history(&self) -> Option<&LocalHistoryItem> {
        match &self.item {
            Item::Episode(episode) => Some(&episode.history),
            Item::File(_) => None,
        }
    }

    pub(super) fn social(&self) -> Option<super::interaction::Target> {
        match &self.item {
            Item::Episode(episode) => Some(episode.social.clone()),
            Item::File(_) => None,
        }
    }

    pub(super) fn matches(&self, series: &str, index: u32) -> bool {
        match &self.item {
            Item::Episode(episode) => {
                episode.history.series_id == series && episode.history.vid_index == index
            }
            Item::File(file) => file.index == index,
        }
    }

    pub(super) fn resume_retained_stream(&self, session: &Session) -> bool {
        self.lease.is_current()
            && (!self.online
                || self.segmented.is_some()
                || self.history().is_some_and(|history| {
                    hongguo_service::play_service::local::resume_retained_stream(
                        &session.state,
                        &history.vid,
                        self.active_definition,
                        &history.series_id,
                        history.vid_index,
                    )
                }))
    }

    pub(super) fn activate_staged(&self, session: &Session, origin: PlaybackOrigin) {
        if self.online
            && let Some(history) = self.history()
        {
            hongguo_service::play_service::local::activate_staged(
                &session.state,
                &history.vid,
                self.active_definition,
                &history.series_id,
                history.vid_index,
                origin,
            );
        }
    }
}

pub(super) async fn prepare_file(
    session: Arc<Session>,
    path: PathBuf,
    index: u32,
    next: Option<u32>,
    resume_at: f64,
) -> AppResult<Playback> {
    let started = Instant::now();
    hongguo_service::runtime::spawn_blocking(move || {
        let lease = session
            .media
            .playback_file(&path)
            .map_err(AppError::Media)?;
        lease
            .prepare_codec_extension(resume_at)
            .map_err(AppError::Media)?;
        log::info!(
            "[Local video] stage=prepared millis={} custom={}",
            started.elapsed().as_millis(),
            lease.frame_source().is_some()
        );
        Ok(Playback {
            lease: Arc::new(lease),
            segmented: None,
            resume_at,
            item: Item::File(FileInfo {
                index,
                title: file_name(&path),
                started,
                native_path: super::local_video::native_path(&path),
            }),
            next_episode: next,
            definitions: Vec::new(),
            expected_duration: None,
            active_definition: 0,
            automatic_definition: false,
            online: false,
            episode_indices: Vec::new(),
            highlight: None,
        })
    })
    .await
    .map_err(|error| AppError::Internal(error.to_string()))?
}

pub(super) async fn prepare(
    session: Arc<Session>,
    id: String,
    episode: u32,
    definition: Option<u32>,
    reset_definition: bool,
    start_position: Option<f64>,
    intent: PlaybackIntent,
) -> AppResult<Playback> {
    let downloaded = session
        .state
        .queue()
        .completed_task(&id, episode)
        .filter(|task| std::path::Path::new(&task.file_path).is_file());
    let response = hongguo_service::play_service::local::resolve_play(
        &session.state,
        &play_request(
            &id,
            episode,
            downloaded.is_some(),
            definition,
            reset_definition,
        ),
        intent,
    )
    .await?;
    if !response.direct {
        return Err(AppError::CodecUnsupported(response.codec));
    }
    let mut archive =
        hongguo_service::series_service::registry::cached(&session.state, &id).await?;
    if !response.online
        && let Some(task) = downloaded
        && hongguo_common::media_url::local_play_url(&task.file_path).as_deref()
            == Some(&response.url)
    {
        include_downloaded_episode(&mut archive, task);
    }
    let series = archive.ok_or_else(|| AppError::NotFound(id.clone()))?;
    let current = series
        .episodes
        .iter()
        .find(|item| item.vid_index == episode)
        .ok_or_else(|| AppError::NotFound(episode.to_string()))?;
    let next_episode = series
        .episodes
        .iter()
        .filter(|item| item.vid_index > episode)
        .map(|item| item.vid_index)
        .min()
        .filter(|_| series.highlight.is_none());
    let social = super::interaction::Target::from_episode(&series, current);
    let episode_indices = series.episodes.iter().map(|item| item.vid_index).collect();
    let expected_duration = (current.duration > 0).then_some(current.duration as f64);
    let history = LocalHistoryItem {
        series_id: id,
        title: series.title,
        cover: series.cover,
        vid_index: episode,
        vid: current.vid.clone(),
        position_ms: 0,
        duration_ms: 0,
        episode_cnt: series.episode_count,
        updated_at_ms: 0,
    };
    let cloud_resume =
        session
            .personal
            .take_position(&session.state, &history.series_id, episode)?;
    let resume_at = start_position.unwrap_or(if response.resume_at > 0.0 {
        response.resume_at
    } else {
        cloud_resume
    });
    let (lease, segmented) = prepare_lease(session, &response.url, resume_at).await?;
    let expected_duration = segmented
        .as_ref()
        .map(super::renderer::Segmented::duration)
        .or(expected_duration);
    log::info!(
        "[Player] source series={} episode={} origin={} customRenderer={}",
        history.series_id,
        episode,
        if response.online { "online" } else { "local" },
        lease.frame_source().is_some()
    );
    Ok(Playback {
        lease,
        segmented,
        resume_at,
        item: Item::Episode(Box::new(Episode { history, social })),
        next_episode,
        definitions: response.definitions,
        expected_duration,
        active_definition: response.definition,
        automatic_definition: response.automatic_definition,
        online: response.online,
        episode_indices,
        highlight: series.highlight.map(|highlight| *highlight),
    })
}

fn include_downloaded_episode(archive: &mut Option<Series>, task: DownloadTask) {
    let series = archive.get_or_insert_with(|| Series {
        series_id: task.series_id,
        title: task.series_title,
        ..Default::default()
    });
    if !series
        .episodes
        .iter()
        .any(|item| item.vid_index == task.vid_index)
    {
        series.episodes.push(hongguo_common::model::Episode {
            vid_index: task.vid_index,
            vid: task.vid,
            title: task.ep_title,
            ..Default::default()
        });
        series.episodes.sort_unstable_by_key(|item| item.vid_index);
    }
}

async fn prepare_lease(
    session: Arc<Session>,
    source: &str,
    resume_at: f64,
) -> AppResult<(Arc<MediaLease>, Option<super::renderer::Segmented>)> {
    use hongguo_common::media_url::{self, LOCAL_SCHEME, STREAM_SCHEME};
    let lease = if let Some(path) =
        source.strip_prefix(&format!("{}/f/", media_url::scheme_base(LOCAL_SCHEME)))
    {
        let path = media_url::resolve_path(path).map_err(|error| AppError::Media(error.into()))?;
        session.media.playback_file(&path)
    } else if let Some(path) = source.strip_prefix(&media_url::scheme_base(STREAM_SCHEME)) {
        if let Some((definition, vid)) = media_url::parse_segment_path(path) {
            let segmented =
                super::renderer::Segmented::open(session, vid, definition, resume_at).await?;
            return Ok((segmented.initial_lease(), Some(segmented)));
        }
        let (definition, vid) = media_url::parse_stream_path(path)
            .ok_or_else(|| AppError::Media("invalid stream source".into()))?;
        wait_for_stream(vid.to_owned(), definition).await?;
        session.media.online(vid.to_owned(), definition)
    } else {
        return Err(AppError::Media("unexpected playback source".into()));
    }
    .map_err(AppError::Media)?;
    lease
        .prepare_codec_extension(resume_at)
        .map_err(AppError::Media)?;
    Ok((Arc::new(lease), None))
}

fn play_request(
    id: &str,
    episode: u32,
    downloaded: bool,
    definition: Option<u32>,
    reset: bool,
) -> PlayRequest {
    PlayRequest {
        series_id: id.into(),
        vid_index: episode,
        file_path: String::new(),
        prefer_online: reset || definition.is_some() || !downloaded,
        definition,
        reset_definition: reset,
        from_video_id: None,
    }
}

async fn wait_for_stream(vid: String, definition: u32) -> AppResult<()> {
    use std::sync::atomic::{AtomicBool, Ordering};
    struct CancelOnDrop(Arc<AtomicBool>);
    impl Drop for CancelOnDrop {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Release);
        }
    }
    let guard = CancelOnDrop(Arc::new(AtomicBool::new(false)));
    let cancelled = guard.0.clone();
    // resolve_play starts filling in the background. A zero-byte read waits
    // for the real stream metadata without fetching or buffering the movie.
    hongguo_service::runtime::spawn_blocking(move || {
        hongguo_stream::read_range_cancellable(&vid, definition, 0, Some(0), move || {
            cancelled.load(Ordering::Acquire)
        })
        .map(|_| ())
        .map_err(|error| AppError::Media(error.to_string()))
    })
    .await
    .map_err(|error| AppError::Internal(format!("等待在线播放信息任务失败: {error}")))?
}
