//! The Kitty graphics commands of youtr. Each picture goes to the terminal one time (`a=t`) and
//! then gets a direct placement on its cells (`a=p`, `c=` and `r=`), as in viewr. youtr does not
//! use Unicode placeholders, because herdr turns them into placements of its own and loses them
//! after some scrolling.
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
/// One placement per picture. A new `a=p` with the same ids moves it.
const PLACEMENT: u32 = 1;

/// What the terminal holds: the sent pictures and the cells of their placements.
#[derive(Debug, Default)]
pub(crate) struct Screen {
    sent: HashSet<u32>,
    placed: HashMap<u32, Rect>,
    /// The size after the last resize. A resize to the same size clears nothing.
    size: Option<(u16, u16)>,
}

impl Screen {
    /// Sends what changed since the last frame: new pictures, moved placements, removed
    /// placements and deleted pictures. `pixels` gives the RGB data of a picture that the
    /// terminal does not have yet.
    pub(crate) fn update<'a>(
        &mut self,
        out: &mut impl Write,
        wanted: &HashMap<u32, Rect>,
        deleted: &[u32],
        mut pixels: impl FnMut(u32) -> Option<(u32, u32, &'a [u8])>,
    ) -> io::Result<()> {
        let mut bytes = Vec::new();
        for id in deleted {
            delete_picture(&mut bytes, *id);
            self.sent.remove(id);
            self.placed.remove(id);
        }
        let gone: Vec<u32> = self
            .placed
            .keys()
            .filter(|id| !wanted.contains_key(id))
            .copied()
            .collect();
        for id in gone {
            delete_placement(&mut bytes, id);
            self.placed.remove(&id);
        }
        let mut wanted: Vec<(u32, Rect)> = wanted.iter().map(|(id, cells)| (*id, *cells)).collect();
        wanted.sort_unstable_by_key(|(id, _)| *id);
        for (id, cells) in wanted {
            if self.sent.insert(id) {
                // An evicted picture has no pixels left, so it gets no placement.
                let Some((width, height, rgb)) = pixels(id) else {
                    self.sent.remove(&id);
                    continue;
                };
                transmit(&mut bytes, id, width, height, rgb);
            }
            if self.placed.get(&id) != Some(&cells) {
                place(&mut bytes, id, cells);
                self.placed.insert(id, cells);
            }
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

/// `a=t`: the RGB pixels in base64 chunks, stored under `id`, without a placement.
fn transmit(bytes: &mut Vec<u8>, id: u32, width: u32, height: u32, rgb: &[u8]) {
    let data = STANDARD.encode(rgb);
    let chunks: Vec<&[u8]> = data.as_bytes().chunks(CHUNK).collect();
    let last = chunks.len().saturating_sub(1);
    for (index, chunk) in chunks.iter().enumerate() {
        let more = u8::from(index < last);
        if index == 0 {
            bytes.extend_from_slice(
                format!("\x1b_Ga=t,f=24,t=d,s={width},v={height},i={id},q=2,m={more};").as_bytes(),
            );
        } else {
            bytes.extend_from_slice(format!("\x1b_Gm={more};").as_bytes());
        }
        bytes.extend_from_slice(chunk);
        bytes.extend_from_slice(b"\x1b\\");
    }
}

/// `a=p`: the picture fills these cells. `C=1` keeps the cursor where it is.
fn place(bytes: &mut Vec<u8>, id: u32, cells: Rect) {
    let (row, column) = (cells.y + 1, cells.x + 1);
    let (columns, rows) = (cells.width, cells.height);
    bytes.extend_from_slice(
        format!(
            "\x1b[{row};{column}H\x1b_Ga=p,i={id},p={PLACEMENT},c={columns},r={rows},C=1,q=2\x1b\\"
        )
        .as_bytes(),
    );
}

/// `d=i`: the placement goes, and the picture stays in the terminal for a later placement.
fn delete_placement(bytes: &mut Vec<u8>, id: u32) {
    bytes.extend_from_slice(format!("\x1b_Ga=d,d=i,i={id},p={PLACEMENT},q=2\x1b\\").as_bytes());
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
        let wanted: HashMap<u32, Rect> = wanted.iter().copied().collect();
        let mut out = Vec::new();
        screen
            .update(&mut out, &wanted, deleted, |_| Some((2, 2, &RGB[..])))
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
        assert_eq!(
            update(&mut screen, &[(7, cells)], &[]),
            "",
            "nothing changed"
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
        assert_eq!(
            update(&mut screen, &[(7, cells)], &[]),
            "",
            "the same size clears nothing"
        );
        screen.resized(100, 24);
        assert!(update(&mut screen, &[(7, cells)], &[]).contains("a=t,"));
    }

    #[test]
    fn a_large_picture_goes_out_in_chunks() {
        let mut bytes = Vec::new();
        transmit(&mut bytes, 3, 64, 64, &[0; 64 * 64 * 3]);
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
    fn delete_all_writes_one_delete_per_id() {
        let mut out = Vec::new();
        delete_all(&mut out, &[3, 17]).unwrap();
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "\x1b_Ga=d,d=I,i=3,q=2\x1b\\\x1b_Ga=d,d=I,i=17,q=2\x1b\\"
        );
    }
}
