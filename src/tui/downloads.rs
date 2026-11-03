//! The download queue: which videos have a file, which one downloads now, and which ones
//! wait. One yt-dlp runs at a time.

use chrono::{DateTime, Duration, Utc};

use crate::{
    model::{ChannelFeed, Video, VideoId},
    tui::app::App,
};

impl App {
    /// The marker of the age line: the file exists, it downloads now, or it waits.
    pub(crate) fn download_marker(&self, video: &VideoId) -> Option<&'static str> {
        if self.downloaded.contains(video) {
            Some("✓")
        } else if self.download.as_ref() == Some(video) {
            Some("↓")
        } else if self.queue.contains(video) {
            Some("…")
        } else {
            None
        }
    }

    /// The automatic downloads: every unwatched full-length video of the last `days` days
    /// without a file, newest first. `days == 0` turns them off. A failed id stays out until
    /// the next start, so a premiere does not fail again in every round. The video of `Enter`
    /// stays in front, also when it is old or watched.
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
                .filter(|video| !self.not_out_yet.contains(&video.id))
                .filter(|video| self.waits(&video.id))
                .collect();
            videos.sort_by_key(|video| std::cmp::Reverse(video.published));
            self.queue = videos.into_iter().map(|video| video.id.clone()).collect();
        }
        if let Some(requested) = self.play_after.clone().filter(|video| self.waits(video)) {
            self.queue.retain(|queued| *queued != requested);
            self.queue.push_front(requested);
        }
    }

    /// A video waits for yt-dlp when it has no file and does not download now.
    fn waits(&self, video: &VideoId) -> bool {
        !self.downloaded.contains(video) && self.download.as_ref() != Some(video)
    }

    /// `Enter` on a video without a file: it goes to the front of the queue and plays when
    /// its download is done. `Enter` also retries a failed download.
    pub(crate) fn request_download(&mut self, video: VideoId) {
        self.failed.remove(&video);
        self.play_after = Some(video.clone());
        if self.download.as_ref() != Some(&video) {
            self.queue.retain(|queued| *queued != video);
            self.queue.push_front(video);
        }
    }

    /// The next download, when yt-dlp is free.
    pub(crate) fn next_download(&mut self) -> Option<VideoId> {
        if self.download.is_some() {
            return None;
        }
        let video = self.queue.pop_front()?;
        self.download = Some(video.clone());
        Some(video)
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
        app.download = Some(VideoId::new("UC1-1"));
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
        assert_eq!(app.next_download(), Some(VideoId::new("a")));
        assert_eq!(app.next_download(), None);
        app.request_download(VideoId::new("c"));
        assert_eq!(app.queue, [VideoId::new("c"), VideoId::new("b")]);
        assert_eq!(app.download_marker(&VideoId::new("a")), Some("↓"));
        assert_eq!(app.download_marker(&VideoId::new("b")), Some("…"));
        assert_eq!(app.status.left(2), "");
        app.status.progress = Some("Downloading".to_owned());
        assert_eq!(app.status.left(2), "Downloading · 2 queued");
    }
}
