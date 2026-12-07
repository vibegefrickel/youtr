//! The watched marks: `w` for one video, `W` for every unwatched video of an entry.

use crate::{
    model::{Video, VideoId},
    tui::{
        app::{App, Command, Overlay, Question},
        frame,
    },
};

impl App {
    /// A watched video leaves the queue and the videos of `d`. When it downloads now, mpv does
    /// not start at the end.
    pub(super) fn toggle_watched(&mut self) -> Option<Command> {
        let video = self.selected_video()?.id.clone();
        let watched = !self.store.watched.remove(&video);
        if watched {
            self.store.watched.insert(video.clone());
            self.downloads.forget(std::slice::from_ref(&video));
        }
        // In `Unwatched` the video leaves the list.
        self.keep_cursor_inside();
        Some(Command::Marked { video, watched })
    }

    /// The unwatched videos of the selected entry that the grid can show, also past the
    /// limit of `All`.
    fn entry_unwatched(&self) -> Vec<VideoId> {
        let videos: Box<dyn Iterator<Item = &Video> + '_> = match self.selected_channel() {
            Some(channel) => Box::new(
                self.feed(channel)
                    .into_iter()
                    .flat_map(|feed| self.shown_unwatched(feed)),
            ),
            None => Box::new(self.unwatched_all()),
        };
        videos.map(|video| video.id.clone()).collect()
    }

    /// `W` asks first, because the marks erase the downloaded files.
    pub(super) fn ask_mark_all(&mut self) {
        let videos = self.entry_unwatched();
        if videos.is_empty() {
            "no unwatched videos".clone_into(&mut self.status.text);
            return;
        }
        self.ask_marks(videos);
    }

    /// When the mark erases a file, the middle click asks first, as `W` does. A slip of the
    /// wheel button must not erase a download.
    pub(crate) fn click_watched(&mut self) -> Option<Command> {
        let video = &self.selected_video()?.id;
        if self.downloads.files.contains(video) && !self.store.watched.contains(video) {
            let video = video.clone();
            self.ask_marks(vec![video]);
            return None;
        }
        self.toggle_watched()
    }

    /// The question of `W` and of the middle click, with the count of the files that go.
    fn ask_marks(&mut self, videos: Vec<VideoId>) {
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
            "mark {} video{} as watched{erase}?",
            videos.len(),
            plural(videos.len())
        ));
        self.overlay = Some(Overlay::Confirm(Question::MarkAll(videos)));
    }

    /// The view of the question while it waits, so the draw and the answer share one view.
    pub(crate) fn question_view(&self) -> Option<frame::QuestionView<'_>> {
        let text = self.status.question.as_deref()?;
        let Some(Overlay::Confirm(question)) = &self.overlay else {
            return None;
        };
        Some(frame::QuestionView {
            text,
            answers: question.answers(),
            cancel: "keep",
        })
    }

    /// Ends the question: `confirmed` runs it, else nothing changes.
    pub(crate) fn answer_question(&mut self, confirmed: bool) -> Option<Command> {
        let Some(Overlay::Confirm(question)) = self
            .overlay
            .take_if(|overlay| matches!(overlay, Overlay::Confirm(_)))
        else {
            return None;
        };
        self.status.question = None;
        match (question, confirmed) {
            (Question::MarkAll(videos), true) => Some(self.mark_all(videos)),
            (Question::Delete(channel), true) => Some(Command::DeleteChannel(channel)),
            (Question::MarkAll(_), false) => {
                "nothing marked".clone_into(&mut self.status.text);
                None
            }
            (Question::Delete(_), false) => {
                "nothing deleted".clone_into(&mut self.status.text);
                None
            }
        }
    }

    /// `w` for every video of the question.
    pub(super) fn mark_all(&mut self, videos: Vec<VideoId>) -> Command {
        for video in &videos {
            self.store.watched.insert(video.clone());
        }
        self.downloads.forget(&videos);
        self.keep_cursor_inside();
        self.status.text = format!("marked {} as watched", videos.len());
        Command::MarkedAll(videos)
    }
}
