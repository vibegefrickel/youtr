//! The downloads window (`z d`) shows the running downloads and the queue. `j` and `k` select an
//! entry, and `x` cancels it.

use crate::{
    model::VideoId,
    tui::{
        app::{App, Command, Overlay},
        keys::Action,
    },
};

/// The selection of the open window. When a download ends, the entries move up. The video wins
/// over the index, because `x` must cancel the video that the user sees selected.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct WindowCursor {
    pub(crate) index: usize,
    pub(crate) video: Option<VideoId>,
}

impl App {
    /// The window takes every key while it is open.
    pub(super) fn apply_download_window(&mut self, action: Action) -> Option<Command> {
        let last = self.downloads.entries().len().saturating_sub(1);
        let cursor = self.window_cursor();
        let cursor = match action {
            Action::Down => (cursor + 1).min(last),
            Action::Up => cursor.saturating_sub(1),
            Action::First => 0,
            Action::Last => last,
            Action::HalfPageDown => (cursor + 4).min(last),
            Action::HalfPageUp => cursor.saturating_sub(4),
            Action::Cancel => return self.cancel_entry(cursor),
            Action::Back | Action::Quit | Action::Downloads => {
                self.overlay = None;
                return None;
            }
            _ => cursor,
        };
        self.select_window_entry(cursor);
        None
    }

    /// The row of the selected video, else the old row inside the entries.
    pub(crate) fn window_cursor(&self) -> usize {
        let entries = self.downloads.entries();
        let Some(Overlay::Downloads(selection)) = &self.overlay else {
            return 0;
        };
        selection
            .video
            .as_ref()
            .and_then(|selected| entries.iter().position(|(video, _)| *video == selected))
            .unwrap_or_else(|| selection.index.min(entries.len().saturating_sub(1)))
    }

    /// Selects the row and remembers its video, so the selection follows the video.
    pub(crate) fn select_window_entry(&mut self, cursor: usize) {
        let video = self
            .downloads
            .entries()
            .get(cursor)
            .map(|(video, _)| (*video).clone());
        self.overlay = Some(Overlay::Downloads(WindowCursor {
            index: cursor,
            video,
        }));
    }

    /// Cancels the selected entry. A running download needs the session to stop yt-dlp.
    fn cancel_entry(&mut self, cursor: usize) -> Option<Command> {
        let video = self
            .downloads
            .entries()
            .get(cursor)
            .map(|(video, _)| (*video).clone())?;
        let title = self.title_or_id(&video).to_owned();
        let ran = self.downloads.cancel(&video);
        self.status.text = format!("cancelled \"{title}\"");
        let last = self.downloads.entries().len().saturating_sub(1);
        self.select_window_entry(cursor.min(last));
        ran.then_some(Command::CancelDownload(video))
    }

    /// `d` in the grid: the selected video downloads without a play afterwards.
    pub(super) fn queue_selected(&mut self) {
        let Some(video) = self.selected_video().map(|video| video.id.clone()) else {
            return;
        };
        let title = self.title_or_id(&video).to_owned();
        self.status.text = if self.downloads.want(video.clone()) {
            format!("queued \"{title}\"")
        } else if self.downloads.files.contains(&video) {
            format!("\"{title}\" is downloaded")
        } else {
            format!("\"{title}\" downloads now")
        };
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        model::VideoId,
        tui::{
            app::{App, Command, Mode, Pane, tests::grid},
            keys::Action,
        },
    };

    fn window_with(videos: &[&str], running: usize) -> App {
        let mut app = grid(1);
        app.downloads
            .queue
            .extend(videos.iter().map(|video| VideoId::new(*video)));
        while app.downloads.next(running).is_some() {}
        app.apply(Action::Downloads);
        app
    }

    #[test]
    fn s_opens_the_window_and_esc_q_and_s_close_it() {
        for close in [Action::Back, Action::Quit, Action::Downloads] {
            let mut app = window_with(&["a"], 1);
            assert_eq!(app.mode(), Mode::Downloads);
            assert_eq!(app.apply(close), None, "{close:?} closes, it does not quit");
            assert_eq!(app.overlay, None);
        }
    }

    #[test]
    fn j_and_k_move_inside_the_entries() {
        let mut app = window_with(&["a", "b", "c"], 2);
        let pane = app.pane;
        app.apply(Action::Up);
        assert_eq!(app.window_cursor(), 0);
        for _ in 0..5 {
            app.apply(Action::Down);
        }
        assert_eq!(app.window_cursor(), 2);
        app.apply(Action::First);
        assert_eq!(app.window_cursor(), 0);
        app.apply(Action::Last);
        assert_eq!(app.window_cursor(), 2);
        assert_eq!(app.pane, pane, "the panes do not move");
    }

    #[test]
    fn x_cancels_a_running_download_with_a_command_and_a_queued_one_without() {
        let mut app = window_with(&["a", "b", "c"], 2);
        assert_eq!(
            app.apply(Action::Cancel),
            Some(Command::CancelDownload(VideoId::new("a")))
        );
        app.apply(Action::Last);
        assert_eq!(app.apply(Action::Cancel), None, "c only waited");
        assert_eq!(app.downloads.entries().len(), 1);
        assert_eq!(app.window_cursor(), 0, "the cursor stays inside");
        assert_eq!(app.status.text, "cancelled \"c\"");
        app.apply(Action::Cancel);
        assert_eq!(
            app.apply(Action::Cancel),
            None,
            "an empty window cancels nothing"
        );
    }

    #[test]
    fn the_cursor_follows_its_video_when_a_download_ends() {
        let mut app = window_with(&["a", "b", "c"], 1);
        app.apply(Action::Down);
        assert_eq!(app.window_cursor(), 1);
        app.downloads.running.clear();
        assert_eq!(app.window_cursor(), 0, "b moved up one row");
        assert_eq!(app.apply(Action::Cancel), None);
        assert_eq!(
            app.downloads.queue,
            [VideoId::new("c")],
            "the key cancels b, the selected video"
        );
    }

    #[test]
    fn d_queues_the_selected_video_and_reports_a_file() {
        let mut app = grid(3);
        app.pane = Pane::Videos;
        let video = app.selected_video().unwrap().id.clone();
        assert_eq!(app.apply(Action::Download), None);
        assert_eq!(app.downloads.queue, std::slice::from_ref(&video));
        assert_eq!(app.downloads.play_after, None, "d plays nothing");
        assert!(app.status.text.starts_with("queued"));
        app.downloads.queue.clear();
        app.downloads.files.insert(video);
        app.apply(Action::Download);
        assert!(app.downloads.queue.is_empty());
        assert!(app.status.text.ends_with("is downloaded"));
    }
}
