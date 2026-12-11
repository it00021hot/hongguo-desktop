use hongguo_common::{AppError, AppResult};
use hongguo_video::timing::{MediaSampleTime, TrackTimeline};

/// Union of presentation intervals; decode order can differ from PTS order.
pub(super) struct Coverage(Vec<(i64, i64)>);

impl Coverage {
    pub(super) fn new(samples: &[MediaSampleTime]) -> AppResult<Self> {
        let mut spans = samples
            .iter()
            .map(|sample| {
                sample
                    .pts
                    .checked_add(i64::from(sample.duration))
                    .map(|end| (sample.pts, end))
                    .ok_or_else(|| AppError::Media("sample presentation end overflow".into()))
            })
            .collect::<AppResult<Vec<_>>>()?;
        spans.sort_unstable();
        let mut merged: Vec<(i64, i64)> = Vec::new();
        for (start, end) in spans {
            if let Some(previous) = merged.last_mut()
                && start <= previous.1
            {
                previous.1 = previous.1.max(end);
            } else {
                merged.push((start, end));
            }
        }
        Ok(Self(merged))
    }

    pub(super) fn contains(&self, ticks: f64) -> bool {
        if !ticks.is_finite() {
            return false;
        }
        self.0
            .get(
                self.0
                    .partition_point(|&(start, _)| start as f64 <= ticks)
                    .wrapping_sub(1),
            )
            .is_some_and(|&(_, end)| ticks < end as f64)
    }

    pub(super) fn movie_end(&self, timeline: &TrackTimeline) -> Option<f64> {
        let timescale = f64::from(timeline.media_timescale);
        timeline.segments().iter().rev().find_map(|segment| {
            let start = segment.media_start_secs? * timescale;
            let rate = segment.media_rate;
            if segment.duration_secs <= 0.0 || rate < 0.0 {
                return None;
            }
            if rate == 0.0 {
                return self
                    .contains(start)
                    .then_some(segment.movie_start_secs + segment.duration_secs);
            }
            let limit = start + segment.duration_secs * rate * timescale;
            let &(_, end) = self.0.get(
                self.0
                    .partition_point(|&(span_start, _)| (span_start as f64) < limit)
                    .checked_sub(1)?,
            )?;
            let end = (end as f64).min(limit);
            (end > start).then(|| {
                segment.movie_start_secs
                    + ((end - start) / timescale / rate).min(segment.duration_secs)
            })
        })
    }
}
