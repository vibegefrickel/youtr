//! The download queue: which videos have a file, which ones download now and which ones wait.

use chrono::{DateTime, Duration, Utc};

use crate::{
    model::{ChannelFeed, Video, VideoId},
    tui::app::App,
};

/// The most downloads that run at the same time, whatever the config says.
pub(crate) const MAX_PARALLEL_DOWNLOADS: usize = 8;

/// One yt-dlp run.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Running {
    pub(crate) video: VideoId,
    /// `None` until yt-dlp knows the size.
    pub(crate) percent: Option<f32>,
}

impl App {
    /// The marker of the age line: the file exists, it downloads now, or it waits.
    pub(crate) fn download_marker(&self, video: &VideoId) -> Option<&'static str> {
        if self.downloaded.contains(video) {
            Some("✓")
        } else if self.is_running(video) {
            Some("↓")
        } else if self.queue.contains(video) {
            Some("…")
        } else {
            None
        }
    }

    pub(crate) fn is_running(&self, video: &VideoId) -> bool {
        self.downloads.iter().any(|running| running.video == *video)
    }

    /// The unwatched videos of the last `days` days without a file, newest first. A failed or
    /// cancelled video stays out until the next start, so it does not come back in every round.
    /// The video of `Enter` stays in front, also when it is old or watched.
    pub(crate) fn rebuild_queue(&mut self, days: u32, now: DateTime<Utc>) {
        self.queue.clear();
        if days > 0 {
            let since = now - Duration::days(i64::from(days));
            let mut videos: Vec<&Video> = self
                .store
                .feeds
                .iter()
                .flat_map(ChannelFeed::full_length)
                .filter(|video| video.published >= since)
                .filter(|video| !self.store.watched.contains(&video.id))
                .filter(|video| !self.failed.contains(&video.id))
                .filter(|video| !self.cancelled.contains(&video.id))
                .filter(|video| !self.not_out_yet.contains(&video.id))
                .filter(|video| self.waits(&video.id))
                .collect();
            videos.sort_by_key(|video| std::cmp::Reverse(video.published));
            self.queue = videos.into_iter().map(|video| video.id.clone()).collect();
        }
        // The videos of `d` come before the automatic ones, in their order.
        let wanted: Vec<VideoId> = self
            .wanted
            .iter()
            .filter(|video| self.waits(video) && !self.failed.contains(video))
            .cloned()
            .collect();
        self.queue.retain(|queued| !wanted.contains(queued));
        for video in wanted.into_iter().rev() {
            self.queue.push_front(video);
        }
        if let Some(requested) = self.play_after.clone().filter(|video| self.waits(video)) {
            self.queue.retain(|queued| *queued != requested);
            self.queue.push_front(requested);
        }
    }

    fn waits(&self, video: &VideoId) -> bool {
        !self.downloaded.contains(video) && !self.is_running(video)
    }

    /// `Enter` on a video without a file: it goes to the front of the queue and plays when
    /// its download is done. `Enter` also retries a failed or cancelled download.
    pub(crate) fn request_download(&mut self, video: VideoId) {
        self.failed.remove(&video);
        self.cancelled.remove(&video);
        self.play_after = Some(video.clone());
        if !self.is_running(&video) {
            self.queue.retain(|queued| *queued != video);
            self.queue.push_front(video);
        }
    }

    /// `d`: the video downloads without a play afterwards. It waits behind the video of `Enter`
    /// and the earlier videos of `d`, but before the automatic ones. `false` when it has a file
    /// or downloads now.
    pub(crate) fn queue_download(&mut self, video: VideoId) -> bool {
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

    /// The front of the queue, while fewer than `parallel` downloads run.
    pub(crate) fn next_download(&mut self, parallel: usize) -> Option<VideoId> {
        if self.downloads.len() >= parallel.clamp(1, MAX_PARALLEL_DOWNLOADS) {
            return None;
        }
        let video = self.queue.pop_front()?;
        self.downloads.push(Running {
            video: video.clone(),
            percent: None,
        });
        Some(video)
    }

    /// Takes the video out of the running downloads. `true` when it ran.
    pub(crate) fn end_download(&mut self, video: &VideoId) -> bool {
        let before = self.downloads.len();
        self.downloads.retain(|running| running.video != *video);
        self.downloads.len() < before
    }

    pub(crate) fn download_progress(&mut self, video: &VideoId, percent: f32) {
        if let Some(running) = self
            .downloads
            .iter_mut()
            .find(|running| running.video == *video)
        {
            running.percent = Some(percent);
        }
    }

    /// The `c` of the downloads window: the video leaves the queue or the running downloads and
    /// stays out of the automatic queue until the next start. `true` when it ran, so the session
    /// stops yt-dlp.
    pub(crate) fn cancel_download(&mut self, video: &VideoId) -> bool {
        self.queue.retain(|queued| queued != video);
        self.wanted.retain(|wanted| wanted != video);
        self.cancelled.insert(video.clone());
        self.play_after.take_if(|requested| requested == video);
        self.end_download(video)
    }

    /// The entries of the downloads window: the running downloads, then the queue.
    pub(crate) fn download_entries(&self) -> Vec<(&VideoId, Option<&Running>)> {
        self.downloads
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
        app.downloaded.insert(VideoId::new("UC1-1"));
        app.rebuild_queue(7, Utc::now());
        assert_eq!(app.queue, [VideoId::new("UC1-2")]);
        app.rebuild_queue(0, Utc::now());
        assert!(app.queue.is_empty());
        app.failed.insert(VideoId::new("UC1-2"));
        app.rebuild_queue(7, Utc::now());
        assert!(app.queue.is_empty(), "a failed id waits for the next start");
    }

    #[test]
    fn the_rebuild_keeps_the_video_of_enter_in_front() {
        let mut store = Store::default();
        store.merge(feed("UC1", "One", 2, 1));
        store.merge(feed("UC2", "Two", 1, 20));
        store.watched.insert(VideoId::new("UC1-0"));
        let mut app = App::new(store, 2);
        app.downloads = vec![Running {
            video: VideoId::new("UC1-1"),
            percent: None,
        }];
        app.request_download(VideoId::new("UC2-0"));
        app.request_download(VideoId::new("UC1-0"));
        app.rebuild_queue(7, Utc::now());
        assert_eq!(app.queue, [VideoId::new("UC1-0")], "watched, but asked for");
        app.request_download(VideoId::new("UC2-0"));
        app.rebuild_queue(0, Utc::now());
        assert_eq!(app.queue, [VideoId::new("UC2-0")], "too old, but asked for");
        app.downloaded.insert(VideoId::new("UC2-0"));
        app.rebuild_queue(7, Utc::now());
        assert!(app.queue.is_empty(), "the file exists");
    }

    #[test]
    fn enter_puts_the_video_in_front_and_one_download_runs() {
        let mut app = grid(1);
        app.queue.extend([VideoId::new("a"), VideoId::new("b")]);
        assert_eq!(app.next_download(1), Some(VideoId::new("a")));
        assert_eq!(app.next_download(1), None);
        app.request_download(VideoId::new("c"));
        assert_eq!(app.queue, [VideoId::new("c"), VideoId::new("b")]);
        assert_eq!(app.download_marker(&VideoId::new("a")), Some("↓"));
        assert_eq!(app.download_marker(&VideoId::new("b")), Some("…"));
        assert_eq!(app.status.left(2), "");
        app.status.progress = Some("Downloading".to_owned());
        assert_eq!(app.status.left(2), "Downloading · 2 queued");
    }

    #[test]
    fn parallel_downloads_run_up_to_the_limit_and_never_more_than_eight() {
        let mut app = grid(1);
        app.queue
            .extend((0..12).map(|index| VideoId::new(format!("v{index}"))));
        while app.next_download(3).is_some() {}
        assert_eq!(app.downloads.len(), 3);
        while app.next_download(50).is_some() {}
        assert_eq!(app.downloads.len(), MAX_PARALLEL_DOWNLOADS);
        assert!(app.end_download(&VideoId::new("v0")));
        assert!(!app.end_download(&VideoId::new("v0")));
        assert_eq!(app.next_download(50), Some(VideoId::new("v8")));
    }

    #[test]
    fn progress_goes_to_its_own_download() {
        let mut app = grid(1);
        app.queue.extend([VideoId::new("a"), VideoId::new("b")]);
        while app.next_download(2).is_some() {}
        app.download_progress(&VideoId::new("b"), 42.0);
        app.download_progress(&VideoId::new("x"), 10.0);
        let percents: Vec<_> = app
            .downloads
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
        assert_eq!(app.next_download(1), Some(VideoId::new("UC1-0")));
        assert_eq!(app.download_entries().len(), 2);
        assert!(app.cancel_download(&VideoId::new("UC1-0")), "it ran");
        assert!(!app.cancel_download(&VideoId::new("UC1-1")), "it waited");
        assert!(app.download_entries().is_empty());
        app.rebuild_queue(7, Utc::now());
        assert!(app.queue.is_empty(), "both stay out");
        app.request_download(VideoId::new("UC1-1"));
        assert_eq!(app.queue, [VideoId::new("UC1-1")]);
        assert!(!app.cancel_download(&VideoId::new("UC1-1")));
        assert_eq!(
            app.play_after, None,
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
        assert_eq!(app.queue, [VideoId::new("UC1-0"), VideoId::new("UC1-1")]);
        app.request_download(VideoId::new("UC2-1"));
        assert!(app.queue_download(VideoId::new("UC2-0")));
        assert!(app.queue_download(VideoId::new("UC1-1")));
        let expected = ["UC2-1", "UC2-0", "UC1-1", "UC1-0"].map(VideoId::new);
        assert_eq!(app.queue, expected);
        app.rebuild_queue(7, Utc::now());
        assert_eq!(app.queue, expected, "the rebuild keeps the order");
        app.downloaded.insert(VideoId::new("UC2-0"));
        assert!(
            !app.queue_download(VideoId::new("UC2-0")),
            "the file exists"
        );
        app.rebuild_queue(7, Utc::now());
        assert_eq!(app.queue, ["UC2-1", "UC1-1", "UC1-0"].map(VideoId::new));
    }
}
