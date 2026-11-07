//! The watched marks: `w` for one video, `W` for every unwatched video of an entry.

use crate::{
    model::{ChannelFeed, VideoId},
    tui::app::{App, Command, Overlay},
};

impl App {
    /// A watched video leaves the queue. When it downloads now, mpv does not start at the end.
    pub(super) fn toggle_watched(&mut self) -> Option<Command> {
        let video = self.selected_video()?.id.clone();
        let watched = !self.store.watched.remove(&video);
        if watched {
            self.store.watched.insert(video.clone());
            self.downloads.queue.retain(|queued| *queued != video);
            if self.downloads.play_after.as_ref() == Some(&video) {
                self.downloads.play_after = None;
            }
        }
        // In `Unwatched` the video leaves the list.
        self.keep_cursor_inside();
        Some(Command::Marked { video, watched })
    }

    /// The unwatched videos of the selected entry that the grid can show, also past the
    /// limit of `All`.
    fn entry_unwatched(&self) -> Vec<VideoId> {
        let feeds: Vec<&ChannelFeed> = match self.selected_channel() {
            Some(channel) => self.feed(channel).into_iter().collect(),
            None => self.store.feeds.iter().collect(),
        };
        feeds
            .into_iter()
            .flat_map(ChannelFeed::full_length)
            .filter(|video| !self.store.watched.contains(&video.id))
            .filter(|video| !self.not_out_yet.contains(&video.id))
            .map(|video| video.id.clone())
            .collect()
    }

    /// `W` asks first, because the marks erase the downloaded files.
    pub(super) fn ask_mark_all(&mut self) {
        let videos = self.entry_unwatched();
        if videos.is_empty() {
            "no unwatched videos".clone_into(&mut self.status.text);
            return;
        }
        let files = videos
            .iter()
            .filter(|video| self.downloads.files.contains(*video))
            .count();
        let plural = |count: usize| if count == 1 { "" } else { "s" };
        let erase = match files {
            0 => String::new(),
            _ => format!(" and erase {files} file{}", plural(files)),
        };
        self.status.question = Some(format!(
            "mark {} video{} as watched{erase}? y/n",
            videos.len(),
            plural(videos.len())
        ));
        self.overlay = Some(Overlay::Confirm(videos));
    }

    /// `w` for every video of the question.
    pub(super) fn mark_all(&mut self, videos: Vec<VideoId>) -> Command {
        for video in &videos {
            self.store.watched.insert(video.clone());
        }
        self.downloads
            .queue
            .retain(|queued| !videos.contains(queued));
        if self
            .downloads
            .play_after
            .as_ref()
            .is_some_and(|video| videos.contains(video))
        {
            self.downloads.play_after = None;
        }
        self.keep_cursor_inside();
        self.status.text = format!("marked {} as watched", videos.len());
        Command::MarkedAll(videos)
    }
}
