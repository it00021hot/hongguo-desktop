use hongguo_nsh_video_api::segment_queue::{self, Item};
use hongguo_video::fragmented::{FragmentPackets, PacketTrack};

pub(super) struct Window {
    pub(super) item: Item,
    pub(super) samples: FragmentPackets,
    pub(super) video: usize,
    pub(super) audio: usize,
}

impl Window {
    pub(super) fn open(item: Item) -> Result<Self, String> {
        let bytes = segment_queue::open(&item.url).ok_or("Split media lease expired")?;
        let samples = FragmentPackets::parse(bytes).map_err(|error| error.to_string())?;
        Ok(Self {
            item,
            samples,
            video: 0,
            audio: 0,
        })
    }

    pub(super) fn reset(&mut self, target: f64) {
        let video = &self.samples.video;
        let offset = video.timeline_offset(self.item.origin_seconds);
        let at = (target * f64::from(video.scale)).round() as i64;
        self.video = video
            .packets
            .iter()
            .enumerate()
            .rev()
            .find(|(_, sample)| sample.sync && sample.pts + offset <= at)
            .map_or(0, |(index, _)| index);
        let audio = &self.samples.audio;
        let offset = audio.timeline_offset(self.item.origin_seconds);
        let at = ((target - 0.12) * f64::from(audio.scale)).round() as i64;
        self.audio = audio
            .packets
            .partition_point(|sample| sample.pts + offset < at);
    }

    pub(super) fn end(&self, episode_duration: f64) -> f64 {
        self.item
            .end_seconds
            .map_or(episode_duration, |end| self.item.origin_seconds + end)
    }

    pub(super) fn track(&mut self, video: bool) -> (&PacketTrack, &mut usize) {
        if video {
            (&self.samples.video, &mut self.video)
        } else {
            (&self.samples.audio, &mut self.audio)
        }
    }
}
