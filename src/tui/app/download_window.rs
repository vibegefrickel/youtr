//! The downloads window (`s`): the running downloads and the queue, `j` and `k` select an
//! entry, `c` cancels it.

use crate::tui::{
    app::{App, Command},
    keys::Action,
};

impl App {
    /// The window takes every key while it is open.
    pub(super) fn apply_download_window(&mut self, action: Action) -> Option<Command> {
        let count = self.download_entries().len();
        let last = count.saturating_sub(1);
        let cursor = self.downloads_window.unwrap_or_default().min(last);
        let cursor = match action {
            Action::Down => (cursor + 1).min(last),
            Action::Up => cursor.saturating_sub(1),
            Action::First => 0,
            Action::Last => last,
            Action::HalfPageDown => (cursor + 4).min(last),
            Action::HalfPageUp => cursor.saturating_sub(4),
            Action::Cancel => return self.cancel_entry(cursor),
            Action::Back | Action::Quit | Action::Downloads => {
                self.downloads_window = None;
                return None;
            }
            _ => cursor,
        };
        self.downloads_window = Some(cursor);
        None
    }

    /// Cancels the selected entry. A running download needs the session to stop yt-dlp.
    fn cancel_entry(&mut self, cursor: usize) -> Option<Command> {
        let video = self
            .download_entries()
            .get(cursor)
            .map(|(video, _)| (*video).clone())?;
        let title = self.title_of(&video).unwrap_or(video.as_str()).to_owned();
        let ran = self.cancel_download(&video);
        self.status.text = format!("cancelled \"{title}\"");
        let last = self.download_entries().len().saturating_sub(1);
        self.downloads_window = Some(cursor.min(last));
        ran.then_some(Command::CancelDownload(video))
    }

    /// `d` in the grid: the selected video downloads without a play afterwards.
    pub(super) fn queue_selected(&mut self) {
        let Some(video) = self.selected_video().map(|video| video.id.clone()) else {
            return;
        };
        let title = self.title_of(&video).unwrap_or(video.as_str()).to_owned();
        self.status.text = if self.queue_download(video.clone()) {
            format!("queued \"{title}\"")
        } else if self.downloaded.contains(&video) {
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
            app::{App, Command, Pane, tests::grid},
            keys::Action,
        },
    };

    fn window_with(videos: &[&str], running: usize) -> App {
        let mut app = grid(1);
        app.queue
            .extend(videos.iter().map(|video| VideoId::new(*video)));
        while app.next_download(running).is_some() {}
        app.apply(Action::Downloads);
        app
    }

    #[test]
    fn s_opens_the_window_and_esc_q_and_s_close_it() {
        for close in [Action::Back, Action::Quit, Action::Downloads] {
            let mut app = window_with(&["a"], 1);
            assert_eq!(app.downloads_window, Some(0));
            assert_eq!(app.apply(close), None, "{close:?} closes, it does not quit");
            assert_eq!(app.downloads_window, None);
        }
    }

    #[test]
    fn j_and_k_move_inside_the_entries() {
        let mut app = window_with(&["a", "b", "c"], 2);
        let pane = app.pane;
        app.apply(Action::Up);
        assert_eq!(app.downloads_window, Some(0));
        for _ in 0..5 {
            app.apply(Action::Down);
        }
        assert_eq!(app.downloads_window, Some(2));
        app.apply(Action::First);
        assert_eq!(app.downloads_window, Some(0));
        app.apply(Action::Last);
        assert_eq!(app.downloads_window, Some(2));
        assert_eq!(app.pane, pane, "the panes do not move");
    }

    #[test]
    fn c_cancels_a_running_download_with_a_command_and_a_queued_one_without() {
        let mut app = window_with(&["a", "b", "c"], 2);
        assert_eq!(
            app.apply(Action::Cancel),
            Some(Command::CancelDownload(VideoId::new("a")))
        );
        app.apply(Action::Last);
        assert_eq!(app.apply(Action::Cancel), None, "c only waited");
        assert_eq!(app.download_entries().len(), 1);
        assert_eq!(app.downloads_window, Some(0), "the cursor stays inside");
        assert_eq!(app.status.text, "cancelled \"c\"");
        app.apply(Action::Cancel);
        assert_eq!(
            app.apply(Action::Cancel),
            None,
            "an empty window cancels nothing"
        );
    }

    #[test]
    fn d_queues_the_selected_video_and_reports_a_file() {
        let mut app = grid(3);
        app.pane = Pane::Videos;
        let video = app.selected_video().unwrap().id.clone();
        assert_eq!(app.apply(Action::Download), None);
        assert_eq!(app.queue, std::slice::from_ref(&video));
        assert_eq!(app.play_after, None, "d plays nothing");
        assert!(app.status.text.starts_with("queued"));
        app.queue.clear();
        app.downloaded.insert(video);
        app.apply(Action::Download);
        assert!(app.queue.is_empty());
        assert!(app.status.text.ends_with("is downloaded"));
    }
}
