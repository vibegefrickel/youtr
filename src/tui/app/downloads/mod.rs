//! The download queue: which videos have a file, which ones download now and which ones wait.

use std::collections::{HashSet, VecDeque};

use jiff::{SignedDuration, Timestamp};

use crate::{
    model::{Video, VideoId},
    tui::app::App,
};

/// The most downloads that run at the same time. A higher config value has no effect.
pub(crate) const MAX_PARALLEL_DOWNLOADS: usize = 8;

/// One yt-dlp run.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Running {
    pub(crate) video: VideoId,
    /// `None` until yt-dlp knows the size.
    pub(crate) percent: Option<f32>,
}

/// The state of the downloads. It knows no feed, so the grid and the queue rules stay apart.
#[derive(Debug, Default)]
pub(crate) struct Downloads {
    /// The yt-dlp runs, in the order of their start.
    pub(crate) running: Vec<Running>,
    /// The ids of the video files in the download directory.
    pub(crate) files: HashSet<VideoId>,
    /// The videos that wait for a download, the next one first.
    pub(crate) queue: VecDeque<VideoId>,
    /// The video of `Enter`. When this download is done, it starts mpv. No other download does.
    pub(crate) play_after: Option<VideoId>,
    /// The failed downloads. The automatic queue skips them until the next start.
    pub(crate) failed: HashSet<VideoId>,
    /// The cancelled downloads. The automatic queue skips them until the next start.
    pub(crate) cancelled: HashSet<VideoId>,
    /// The videos of `d`, which download without a play afterwards.
    pub(crate) wanted: Vec<VideoId>,
    /// The cancelled runs whose partial files the session did not erase yet. Such a video waits
    /// in the queue, so the erase cannot hit the files of a new run.
    pub(crate) erasing: HashSet<VideoId>,
}

impl App {
    /// The unwatched videos of the last `days` days without a file, newest first. The store
    /// knows the videos, and `Downloads::rebuild` puts them in order.
    pub(crate) fn rebuild_queue(&mut self, days: u32, now: Timestamp) {
        let mut automatic: Vec<&Video> = Vec::new();
        if days > 0 {
            // A huge `auto_download_days` stops at the start of the jiff range and takes every
            // video. A `SignedDuration` gives no error, so `Timestamp::MIN` is only a fallback.
            let since = now
                .saturating_sub(SignedDuration::from_hours(24 * i64::from(days)))
                .unwrap_or(Timestamp::MIN);
            automatic = self
                .unwatched_all()
                .filter(|video| video.published >= since)
                .collect();
            automatic.sort_by_key(|video| std::cmp::Reverse(video.published));
        }
        let automatic = automatic
            .into_iter()
            .map(|video| video.id.clone())
            .collect();
        self.downloads.rebuild(automatic, &self.not_out_yet);
    }
}

impl Downloads {
    /// The marker of the age line: the file exists, it downloads now, or it waits.
    pub(crate) fn marker(&self, video: &VideoId) -> Option<&'static str> {
        if self.files.contains(video) {
            Some("✓")
        } else if self.is_running(video) {
            Some("↓")
        } else if self.queue.contains(video) {
            Some("…")
        } else {
            None
        }
    }

    /// `true` while yt-dlp runs for the video, so no second run starts.
    pub(crate) fn is_running(&self, video: &VideoId) -> bool {
        self.running.iter().any(|running| running.video == *video)
    }

    /// Fills the queue again: the video of `Enter` first, then the videos of `d`, then the
    /// `automatic` ones. A failed or cancelled video stays out until the next start, so it does
    /// not come back in every round. A video in `not_out_yet` stays out too.
    pub(crate) fn rebuild(&mut self, automatic: Vec<VideoId>, not_out_yet: &HashSet<VideoId>) {
        let automatic: VecDeque<VideoId> = automatic
            .into_iter()
            .filter(|video| !self.failed.contains(video) && !self.cancelled.contains(video))
            .filter(|video| self.waits(video))
            .collect();
        self.queue = automatic;
        let wanted: Vec<VideoId> = self
            .wanted
            .iter()
            .filter(|video| self.waits(video) && !self.failed.contains(video))
            .filter(|video| !not_out_yet.contains(video))
            .cloned()
            .collect();
        self.queue.retain(|queued| !wanted.contains(queued));
        for video in wanted.into_iter().rev() {
            self.queue.push_front(video);
        }
        // When the video of `Enter` is old or watched, it stays in front too.
        if let Some(requested) = self.play_after.clone().filter(|video| self.waits(video)) {
            self.queue.retain(|queued| *queued != requested);
            self.queue.push_front(requested);
        }
    }

    fn waits(&self, video: &VideoId) -> bool {
        !self.files.contains(video) && !self.is_running(video)
    }

    /// `Enter` on a video without a file: the video goes to the front of the queue. When its
    /// download is done, the video plays. `Enter` also retries a failed or cancelled download.
    /// An earlier `Enter` that still waits keeps its download as a `d`, so a rebuild keeps it too.
    pub(crate) fn request(&mut self, video: VideoId) {
        self.failed.remove(&video);
        self.cancelled.remove(&video);
        if let Some(earlier) = self
            .play_after
            .replace(video.clone())
            .filter(|earlier| *earlier != video && self.queue.contains(earlier))
            && !self.wanted.contains(&earlier)
        {
            self.wanted.insert(0, earlier);
        }
        if !self.is_running(&video) {
            self.queue.retain(|queued| *queued != video);
            self.queue.push_front(video);
        }
    }

    /// `d`: the video downloads without a play afterwards. It waits behind the video of `Enter`
    /// and the earlier videos of `d`, but before the automatic ones. When the video has a file
    /// or downloads now, the result is `false`.
    pub(crate) fn want(&mut self, video: VideoId) -> bool {
        if !self.waits(&video) {
            return false;
        }
        self.failed.remove(&video);
        self.cancelled.remove(&video);
        if !self.wanted.contains(&video) {
            self.wanted.push(video.clone());
        }
        self.queue.retain(|queued| *queued != video);
        let front = self
            .queue
            .iter()
            .take_while(|queued| {
                self.play_after.as_ref() == Some(*queued) || self.wanted.contains(queued)
            })
            .count();
        self.queue.insert(front, video);
        true
    }

    /// A watched video or a video that is not out yet leaves the queue, the videos of `d` and
    /// the play after its download. Then the next refresh round does not queue it again.
    pub(crate) fn forget(&mut self, videos: &[VideoId]) {
        self.wanted.retain(|wanted| !videos.contains(wanted));
        self.queue.retain(|queued| !videos.contains(queued));
        self.play_after
            .take_if(|requested| videos.contains(requested));
    }

    /// The front of the queue, while fewer than `parallel` downloads run.
    pub(crate) fn next(&mut self, parallel: usize) -> Option<VideoId> {
        if self.running.len() >= parallel.clamp(1, MAX_PARALLEL_DOWNLOADS) {
            return None;
        }
        let position = self
            .queue
            .iter()
            .position(|video| !self.erasing.contains(video))?;
        let video = self.queue.remove(position)?;
        self.running.push(Running {
            video: video.clone(),
            percent: None,
        });
        Some(video)
    }

    /// Takes the video out of the running downloads. A video that ran also leaves the videos of
    /// `d`, so a later erase of its file does not queue it again. When the video ran, the result
    /// is `true`.
    pub(crate) fn end(&mut self, video: &VideoId) -> bool {
        let before = self.running.len();
        self.running.retain(|running| running.video != *video);
        let ran = self.running.len() < before;
        if ran {
            self.wanted.retain(|wanted| wanted != video);
        }
        ran
    }

    /// Keeps the percent of a run for the progress bar and the message row.
    pub(crate) fn progress(&mut self, video: &VideoId, percent: f32) {
        if let Some(running) = self
            .running
            .iter_mut()
            .find(|running| running.video == *video)
        {
            running.percent = Some(percent);
        }
    }

    /// The `x` of the downloads window: the video leaves the queue or the running downloads. It
    /// stays out of the automatic queue until the next start. When the video ran, the result is
    /// `true`, so the session stops yt-dlp.
    pub(crate) fn cancel(&mut self, video: &VideoId) -> bool {
        self.queue.retain(|queued| queued != video);
        self.wanted.retain(|wanted| wanted != video);
        self.cancelled.insert(video.clone());
        self.play_after.take_if(|requested| requested == video);
        self.end(video)
    }

    /// The entries of the downloads window: the running downloads, then the queue.
    pub(crate) fn entries(&self) -> Vec<(&VideoId, Option<&Running>)> {
        self.running
            .iter()
            .map(|running| (&running.video, Some(running)))
            .chain(self.queue.iter().map(|video| (video, None)))
            .collect()
    }
}

#[cfg(test)]
mod tests;
