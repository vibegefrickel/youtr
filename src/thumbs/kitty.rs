//! The Kitty graphics commands of youtr. Each picture goes to the terminal one time (`a=t`) and
//! then gets a direct placement on its cells (`a=p`, `c=` and `r=`). youtr does not use Unicode
//! placeholders, because herdr turns them into placements of its own and loses them after some
//! scrolling.
//!
//! A clear of the screen (`ESC [ 2 J`) deletes the visible placements and then every picture
//! without a placement. kitty, Ghostty and the libghostty in herdr all do this. When the size
//! changes, ratatui clears the screen, so a resize to a new size sends every picture again.

use std::{
    collections::{HashMap, HashSet},
    io::{self, Write},
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use ratatui::layout::Rect;

/// The base64 bytes of one transmit chunk, as the protocol allows.
const CHUNK: usize = 4096;
/// The cells of each picture in one frame. A picture can show in several places, for example
/// the newest video in `All` and in `Unwatched`. The n-th cells get the placement id n.
pub(crate) type Placements = HashMap<u32, Vec<Rect>>;

/// The pixels of one picture: 24-bit RGB, or 32-bit RGBA when `alpha` is `true`.
pub(crate) struct Pixels<'a> {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) data: &'a [u8],
    pub(crate) alpha: bool,
}

/// What the terminal holds: the sent pictures and the cells of their placements. A new `a=p`
/// with the same picture id and placement id moves a placement.
#[derive(Debug, Default)]
pub(crate) struct Screen {
    sent: HashSet<u32>,
    /// The cells by picture id and placement id.
    placed: HashMap<(u32, u32), Rect>,
    /// The size after the last resize. A resize to the same size clears nothing.
    size: Option<(u16, u16)>,
}

impl Screen {
    /// Sends the frame: deleted pictures, removed placements, new pictures and every placement of
    /// the frame, also an unchanged one. `pixels` gives the data of a picture that the terminal
    /// does not have yet.
    pub(crate) fn update<'a>(
        &mut self,
        out: &mut impl Write,
        wanted: &Placements,
        deleted: &[u32],
        mut pixels: impl FnMut(u32) -> Option<Pixels<'a>>,
    ) -> io::Result<()> {
        let mut bytes = Vec::new();
        for id in deleted {
            delete_picture(&mut bytes, *id);
            self.sent.remove(id);
            self.placed.retain(|(placed, _), _| placed != id);
        }
        let wanted = numbered(wanted);
        let mut gone: Vec<(u32, u32)> = self
            .placed
            .keys()
            .filter(|key| !wanted.iter().any(|(wanted, _)| wanted == *key))
            .copied()
            .collect();
        gone.sort_unstable();
        for key in gone {
            delete_placement(&mut bytes, key);
            self.placed.remove(&key);
        }
        for (key, cells) in wanted {
            let id = key.0;
            if self.sent.insert(id) {
                // An evicted picture has no pixels left, so it gets no placement.
                let Some(picture) = pixels(id) else {
                    self.sent.remove(&id);
                    continue;
                };
                transmit(&mut bytes, id, &picture);
            }
            // Each frame places every picture again: a placement is a few bytes, and a terminal
            // or a multiplexer that dropped one gets it back in the next frame.
            place(&mut bytes, key, cells);
            self.placed.insert(key, cells);
        }
        if bytes.is_empty() {
            return Ok(());
        }
        // The cursor goes back to where ratatui left it.
        out.write_all(b"\x1b7")?;
        out.write_all(&bytes)?;
        out.write_all(b"\x1b8")?;
        out.flush()
    }

    /// A resize to a new size clears the screen, and the clear deletes every picture. The next
    /// update sends and places every picture again.
    pub(crate) fn resized(&mut self, columns: u16, rows: u16) {
        if self.size.replace((columns, rows)) == Some((columns, rows)) {
            return;
        }
        self.cleared();
    }

    /// The terminal holds no picture any more, for example after a multiplexer dropped them
    /// while another app had the focus. The next update sends and places every picture again.
    pub(crate) fn cleared(&mut self) {
        self.sent.clear();
        self.placed.clear();
    }

    /// The ids of the sent pictures, for the delete at the end.
    pub(crate) fn sent(&self) -> Vec<u32> {
        let mut ids: Vec<u32> = self.sent.iter().copied().collect();
        ids.sort_unstable();
        ids
    }
}

/// The placements of a frame by picture id and placement id, sorted, so the bytes stay the same
/// for the same frame.
fn numbered(wanted: &Placements) -> Vec<((u32, u32), Rect)> {
    let mut numbered: Vec<((u32, u32), Rect)> = wanted
        .iter()
        .flat_map(|(id, cells)| {
            (1..)
                .zip(cells)
                .map(move |(placement, cells)| ((*id, placement), *cells))
        })
        .collect();
    numbered.sort_unstable_by_key(|(key, _)| *key);
    numbered
}

/// `a=t`: the pixels in base64 chunks, stored under `id`, without a placement. RGBA goes out
/// only for a picture with alpha, because it is a third larger than RGB.
fn transmit(bytes: &mut Vec<u8>, id: u32, picture: &Pixels<'_>) {
    let Pixels {
        width,
        height,
        alpha,
        ..
    } = *picture;
    let format = if alpha { 32 } else { 24 };
    let data = STANDARD.encode(picture.data);
    let chunks: Vec<&[u8]> = data.as_bytes().chunks(CHUNK).collect();
    let last = chunks.len().saturating_sub(1);
    for (index, chunk) in chunks.iter().enumerate() {
        let more = u8::from(index < last);
        if index == 0 {
            bytes.extend_from_slice(
                format!("\x1b_Ga=t,f={format},t=d,s={width},v={height},i={id},q=2,m={more};")
                    .as_bytes(),
            );
        } else {
            bytes.extend_from_slice(format!("\x1b_Gm={more};").as_bytes());
        }
        bytes.extend_from_slice(chunk);
        bytes.extend_from_slice(b"\x1b\\");
    }
}

/// `a=p`: the picture fills these cells. `C=1` keeps the cursor where it is.
fn place(bytes: &mut Vec<u8>, (id, placement): (u32, u32), cells: Rect) {
    let (row, column) = (cells.y + 1, cells.x + 1);
    let (columns, rows) = (cells.width, cells.height);
    bytes.extend_from_slice(
        format!(
            "\x1b[{row};{column}H\x1b_Ga=p,i={id},p={placement},c={columns},r={rows},C=1,q=2\x1b\\"
        )
        .as_bytes(),
    );
}

/// `d=i`: the placement goes, and the picture stays in the terminal for a later placement.
fn delete_placement(bytes: &mut Vec<u8>, (id, placement): (u32, u32)) {
    bytes.extend_from_slice(format!("\x1b_Ga=d,d=i,i={id},p={placement},q=2\x1b\\").as_bytes());
}

/// `d=I`: the picture and its placements go, so the store of the terminal stays small.
fn delete_picture(bytes: &mut Vec<u8>, id: u32) {
    bytes.extend_from_slice(format!("\x1b_Ga=d,d=I,i={id},q=2\x1b\\").as_bytes());
}

pub(crate) fn delete_all(out: &mut impl Write, ids: &[u32]) -> io::Result<()> {
    if ids.is_empty() {
        return Ok(());
    }
    let mut bytes = Vec::new();
    for id in ids {
        delete_picture(&mut bytes, *id);
    }
    out.write_all(&bytes)?;
    out.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    const RGB: [u8; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];

    fn update(screen: &mut Screen, wanted: &[(u32, Rect)], deleted: &[u32]) -> String {
        let mut placements = Placements::new();
        for (id, cells) in wanted {
            placements.entry(*id).or_default().push(*cells);
        }
        let wanted = placements;
        let mut out = Vec::new();
        screen
            .update(&mut out, &wanted, deleted, |_| {
                Some(Pixels {
                    width: 2,
                    height: 2,
                    data: &RGB[..],
                    alpha: false,
                })
            })
            .unwrap();
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn a_new_picture_goes_out_once_and_gets_its_cells() {
        let mut screen = Screen::default();
        let cells = Rect::new(4, 2, 10, 5);
        let first = update(&mut screen, &[(7, cells)], &[]);
        assert!(
            first.starts_with("\x1b7") && first.ends_with("\x1b8"),
            "{first:?}"
        );
        assert!(first.contains("\x1b_Ga=t,f=24,t=d,s=2,v=2,i=7,q=2,m=0;AQIDBAUGBwgJCgsM\x1b\\"));
        assert!(first.contains("\x1b[3;5H\x1b_Ga=p,i=7,p=1,c=10,r=5,C=1,q=2\x1b\\"));
        let same = update(&mut screen, &[(7, cells)], &[]);
        assert!(
            !same.contains("a=t"),
            "the same frame sends no pixels: {same:?}"
        );
        assert!(
            same.contains("\x1b[3;5H\x1b_Ga=p,i=7,p=1"),
            "the same frame places again: {same:?}"
        );
        let moved = update(&mut screen, &[(7, Rect::new(4, 9, 10, 5))], &[]);
        assert!(!moved.contains("a=t"), "a move sends no pixels: {moved:?}");
        assert!(moved.contains("\x1b[10;5H\x1b_Ga=p,i=7,p=1"));
    }

    #[test]
    fn a_picture_off_the_screen_loses_its_placement_and_keeps_its_data() {
        let mut screen = Screen::default();
        update(&mut screen, &[(7, Rect::new(0, 0, 4, 2))], &[]);
        let gone = update(&mut screen, &[], &[]);
        assert_eq!(gone, "\x1b7\x1b_Ga=d,d=i,i=7,p=1,q=2\x1b\\\x1b8");
        let back = update(&mut screen, &[(7, Rect::new(0, 0, 4, 2))], &[]);
        assert!(
            !back.contains("a=t") && back.contains("a=p,i=7"),
            "{back:?}"
        );
    }

    #[test]
    fn a_deleted_picture_goes_out_again_when_it_comes_back() {
        let mut screen = Screen::default();
        update(&mut screen, &[(7, Rect::new(0, 0, 4, 2))], &[]);
        let deleted = update(&mut screen, &[], &[7]);
        assert!(deleted.contains("\x1b_Ga=d,d=I,i=7,q=2\x1b\\"));
        assert!(
            !deleted.contains("d=i,"),
            "the picture delete covers the placement"
        );
        assert!(screen.sent().is_empty());
        let again = update(&mut screen, &[(7, Rect::new(0, 0, 4, 2))], &[]);
        assert!(again.contains("a=t,") && again.contains("a=p,i=7"));
    }

    #[test]
    fn a_resize_to_a_new_size_sends_every_picture_again() {
        let mut screen = Screen::default();
        let cells = Rect::new(0, 0, 4, 2);
        update(&mut screen, &[(7, cells)], &[]);
        screen.resized(80, 24);
        let again = update(&mut screen, &[(7, cells)], &[]);
        assert!(
            again.contains("a=t,") && again.contains("a=p,i=7"),
            "the clear deleted the picture: {again:?}"
        );
        screen.resized(80, 24);
        assert!(
            !update(&mut screen, &[(7, cells)], &[]).contains("a=t,"),
            "the same size clears nothing"
        );
        screen.cleared();
        assert!(
            update(&mut screen, &[(7, cells)], &[]).contains("a=t,"),
            "a cleared screen gets every picture again"
        );
        screen.resized(100, 24);
        assert!(update(&mut screen, &[(7, cells)], &[]).contains("a=t,"));
    }

    #[test]
    fn a_picture_in_two_places_gets_two_placements() {
        let mut screen = Screen::default();
        let (all, unwatched) = (Rect::new(0, 0, 4, 2), Rect::new(0, 2, 4, 2));
        let both = update(&mut screen, &[(7, all), (7, unwatched)], &[]);
        assert_eq!(both.matches("a=t,").count(), 1, "one transmit: {both:?}");
        assert!(both.contains("\x1b[1;1H\x1b_Ga=p,i=7,p=1,c=4,r=2"));
        assert!(both.contains("\x1b[3;1H\x1b_Ga=p,i=7,p=2,c=4,r=2"));
        let one = update(&mut screen, &[(7, all)], &[]);
        assert!(one.contains("\x1b_Ga=d,d=i,i=7,p=2,q=2\x1b\\"), "{one:?}");
        assert!(
            one.contains("a=p,i=7,p=1") && !one.contains("a=p,i=7,p=2"),
            "{one:?}"
        );
    }

    #[test]
    fn a_large_picture_goes_out_in_chunks() {
        let mut bytes = Vec::new();
        let data = [0; 64 * 64 * 3];
        let picture = Pixels {
            width: 64,
            height: 64,
            data: &data,
            alpha: false,
        };
        transmit(&mut bytes, 3, &picture);
        let text = String::from_utf8(bytes).unwrap();
        assert_eq!(
            text.matches("\x1b_G").count(),
            4,
            "16 KB of base64 in 4 KB chunks"
        );
        assert!(text.contains("q=2,m=1;"));
        assert!(text.contains("\x1b_Gm=0;"));
    }

    #[test]
    fn a_picture_with_alpha_goes_out_as_rgba() {
        let mut bytes = Vec::new();
        let data = [9; 2 * 2 * 4];
        let picture = Pixels {
            width: 2,
            height: 2,
            data: &data,
            alpha: true,
        };
        transmit(&mut bytes, 5, &picture);
        let text = String::from_utf8(bytes).unwrap();
        assert!(
            text.starts_with("\x1b_Ga=t,f=32,t=d,s=2,v=2,i=5,"),
            "{text:?}"
        );
    }

    #[test]
    fn delete_all_writes_one_delete_per_id() {
        let mut out = Vec::new();
        delete_all(&mut out, &[3, 17]).unwrap();
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "\x1b_Ga=d,d=I,i=3,q=2\x1b\\\x1b_Ga=d,d=I,i=17,q=2\x1b\\"
        );
    }
}
