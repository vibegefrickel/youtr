//! The channel feeds: the Atom parse, the fetch of one channel and the refresh round over all
//! of them. The avatars and the Takeout import live here too, because they fetch or write the
//! same channel data.

pub(crate) mod avatar;
mod fetch;
pub(crate) mod import;
mod parse;
mod refresh;

pub(crate) use fetch::http_client;
pub(crate) use refresh::{refresh_all, refresh_once};
