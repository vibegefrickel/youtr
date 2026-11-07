//! The download queue: which videos have a file, which ones download now and which ones wait.

use std::collections::{HashSet, VecDeque};

use chrono::{DateTime, Duration, Utc};

use crate::{
    model::{ChannelFeed, Video, VideoId},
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
    pub(crate) fn rebuild_queue(&mut self, days: u32, now: DateTime<Utc>) {
        let mut automatic: Vec<&Video> = Vec::new();
        if days > 0 {
            let since = now - Duration::days(i64::from(days));
            automatic = self
                .store
                .feeds
                .iter()
                .flat_map(ChannelFeed::full_length)
                .filter(|video| video.published >= since)
                .filter(|video| !self.store.watched.contains(&video.id))
                .filter(|video| !self.not_out_yet.contains(&video.id))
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
        // The videos of `d` come before the automatic ones, in their order.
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
    pub(crate) fn request(&mut self, video: VideoId) {
        self.failed.remove(&video);
        self.cancelled.remove(&video);
        self.play_after = Some(video.clone());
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

    /// A video that is not out yet leaves the queue and the videos of `d`, so it does not come
    /// back with every refresh round.
    pub(crate) fn forget(&mut self, video: &VideoId) {
        self.wanted.retain(|wanted| wanted != video);
        self.queue.retain(|queued| queued != video);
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

    /// Takes the video out of the running downloads. When the video ran, the result is `true`.
    pub(crate) fn end(&mut self, video: &VideoId) -> bool {
        let before = self.running.len();
        self.running.retain(|running| running.video != *video);
        self.running.len() < before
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

    /// The `c` of the downloads window: the video leaves the queue or the running downloads. It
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
mod tests {
    use super::*;
    use crate::{
        store::Store,
        tui::app::tests::{feed, grid},
    };

    #[test]
    fn the_queue_takes_only_new_unwatched_videos_without_a_file() {
        let mut store = Store::default();
        store.merge(feed("UC1", "One", 3, 1));
        store.merge(feed("UC2", "Two", 1, 20));
        store.watched.insert(VideoId::new("UC1-0"));
        let mut app = App::new(store, 2);
        app.downloads.files.insert(VideoId::new("UC1-1"));
        app.rebuild_queue(7, Utc::now());
        assert_eq!(app.downloads.queue, [VideoId::new("UC1-2")]);
        app.rebuild_queue(0, Utc::now());
        assert!(app.downloads.queue.is_empty());
        app.downloads.failed.insert(VideoId::new("UC1-2"));
        app.rebuild_queue(7, Utc::now());
        assert!(
            app.downloads.queue.is_empty(),
            "a failed id waits for the next start"
        );
    }

    #[test]
    fn the_rebuild_keeps_the_video_of_enter_in_front() {
        let mut store = Store::default();
        store.merge(feed("UC1", "One", 2, 1));
        store.merge(feed("UC2", "Two", 1, 20));
        store.watched.insert(VideoId::new("UC1-0"));
        let mut app = App::new(store, 2);
        app.downloads.running = vec![Running {
            video: VideoId::new("UC1-1"),
            percent: None,
        }];
        app.downloads.request(VideoId::new("UC2-0"));
        app.downloads.request(VideoId::new("UC1-0"));
        app.rebuild_queue(7, Utc::now());
        assert_eq!(
            app.downloads.queue,
            [VideoId::new("UC1-0")],
            "watched, but asked for"
        );
        app.downloads.request(VideoId::new("UC2-0"));
        app.rebuild_queue(0, Utc::now());
        assert_eq!(
            app.downloads.queue,
            [VideoId::new("UC2-0")],
            "too old, but asked for"
        );
        app.downloads.files.insert(VideoId::new("UC2-0"));
        app.rebuild_queue(7, Utc::now());
        assert!(app.downloads.queue.is_empty(), "the file exists");
    }

    #[test]
    fn enter_puts_the_video_in_front_and_one_download_runs() {
        let mut app = grid(1);
        app.downloads
            .queue
            .extend([VideoId::new("a"), VideoId::new("b")]);
        assert_eq!(app.downloads.next(1), Some(VideoId::new("a")));
        assert_eq!(app.downloads.next(1), None);
        app.downloads.request(VideoId::new("c"));
        assert_eq!(app.downloads.queue, [VideoId::new("c"), VideoId::new("b")]);
        assert_eq!(app.downloads.marker(&VideoId::new("a")), Some("↓"));
        assert_eq!(app.downloads.marker(&VideoId::new("b")), Some("…"));
        assert_eq!(app.status.left(2), "");
        app.status.progress = Some("Downloading".to_owned());
        assert_eq!(app.status.left(2), "Downloading · 2 queued");
        "2 columns".clone_into(&mut app.status.text);
        assert_eq!(app.status.left(0), "2 columns · Downloading");
    }

    #[test]
    fn parallel_downloads_run_up_to_the_limit_and_never_more_than_eight() {
        let mut downloads = Downloads::default();
        downloads
            .queue
            .extend((0..12).map(|index| VideoId::new(format!("v{index}"))));
        while downloads.next(3).is_some() {}
        assert_eq!(downloads.running.len(), 3);
        while downloads.next(50).is_some() {}
        assert_eq!(downloads.running.len(), MAX_PARALLEL_DOWNLOADS);
        assert!(downloads.end(&VideoId::new("v0")));
        assert!(!downloads.end(&VideoId::new("v0")));
        assert_eq!(downloads.next(50), Some(VideoId::new("v8")));
    }

    #[test]
    fn progress_goes_to_its_own_download() {
        let mut downloads = Downloads::default();
        downloads
            .queue
            .extend([VideoId::new("a"), VideoId::new("b")]);
        while downloads.next(2).is_some() {}
        downloads.progress(&VideoId::new("b"), 42.0);
        downloads.progress(&VideoId::new("x"), 10.0);
        let percents: Vec<_> = downloads
            .running
            .iter()
            .map(|running| running.percent)
            .collect();
        assert_eq!(percents, [None, Some(42.0)]);
    }

    #[test]
    fn a_cancelled_video_stays_out_of_the_queue_until_enter() {
        let mut store = Store::default();
        store.merge(feed("UC1", "One", 2, 1));
        let mut app = App::new(store, 2);
        app.rebuild_queue(7, Utc::now());
        assert_eq!(app.downloads.next(1), Some(VideoId::new("UC1-0")));
        assert_eq!(app.downloads.entries().len(), 2);
        assert!(app.downloads.cancel(&VideoId::new("UC1-0")), "it ran");
        assert!(!app.downloads.cancel(&VideoId::new("UC1-1")), "it waited");
        assert!(app.downloads.entries().is_empty());
        app.rebuild_queue(7, Utc::now());
        assert!(app.downloads.queue.is_empty(), "both stay out");
        app.downloads.request(VideoId::new("UC1-1"));
        assert_eq!(app.downloads.queue, [VideoId::new("UC1-1")]);
        assert!(!app.downloads.cancel(&VideoId::new("UC1-1")));
        assert_eq!(
            app.downloads.play_after, None,
            "a cancel drops the play after the download"
        );
    }

    #[test]
    fn d_queues_behind_enter_and_earlier_d_and_survives_a_rebuild() {
        let mut store = Store::default();
        store.merge(feed("UC1", "One", 2, 1));
        store.merge(feed("UC2", "Two", 2, 30));
        let mut app = App::new(store, 2);
        app.rebuild_queue(7, Utc::now());
        assert_eq!(
            app.downloads.queue,
            [VideoId::new("UC1-0"), VideoId::new("UC1-1")]
        );
        app.downloads.request(VideoId::new("UC2-1"));
        assert!(app.downloads.want(VideoId::new("UC2-0")));
        assert!(app.downloads.want(VideoId::new("UC1-1")));
        let expected = ["UC2-1", "UC2-0", "UC1-1", "UC1-0"].map(VideoId::new);
        assert_eq!(app.downloads.queue, expected);
        app.rebuild_queue(7, Utc::now());
        assert_eq!(app.downloads.queue, expected, "the rebuild keeps the order");
        app.downloads.files.insert(VideoId::new("UC2-0"));
        assert!(
            !app.downloads.want(VideoId::new("UC2-0")),
            "the file exists"
        );
        app.rebuild_queue(7, Utc::now());
        assert_eq!(
            app.downloads.queue,
            ["UC2-1", "UC1-1", "UC1-0"].map(VideoId::new)
        );
    }

    #[test]
    fn the_rebuild_puts_enter_then_d_then_the_automatic_videos() {
        let ids = |names: &[&str]| names.iter().map(|name| VideoId::new(*name)).collect();
        let mut downloads = Downloads::default();
        downloads.files.insert(VideoId::new("file"));
        downloads.failed.insert(VideoId::new("failed"));
        downloads.cancelled.insert(VideoId::new("cancelled"));
        assert!(downloads.want(VideoId::new("d1")));
        assert!(downloads.want(VideoId::new("premiere")));
        assert!(downloads.want(VideoId::new("d2")));
        downloads.request(VideoId::new("enter"));
        let not_out_yet = HashSet::from([VideoId::new("premiere")]);
        let automatic = ids(&["new", "file", "failed", "cancelled", "d1", "old"]);
        downloads.rebuild(automatic, &not_out_yet);
        let expected: Vec<VideoId> = ids(&["enter", "d1", "d2", "new", "old"]);
        assert_eq!(downloads.queue, expected);
    }

    #[test]
    fn next_skips_a_video_whose_erase_runs_and_forget_drops_it() {
        let mut downloads = Downloads::default();
        downloads
            .queue
            .extend([VideoId::new("a"), VideoId::new("b")]);
        downloads.erasing.insert(VideoId::new("a"));
        assert_eq!(downloads.next(4), Some(VideoId::new("b")));
        assert_eq!(downloads.next(4), None, "a waits for its erase");
        downloads.erasing.clear();
        assert!(downloads.want(VideoId::new("c")));
        downloads.forget(&VideoId::new("c"));
        assert!(downloads.wanted.is_empty());
        assert_eq!(downloads.queue, [VideoId::new("a")]);
    }
}
