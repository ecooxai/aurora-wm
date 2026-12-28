//! The mouse pointer: the cursor theme's own arrow at the screen's scale, so it
//! has the same size over Aurora as over any app. X's built-in `cursor` font
//! has one size only, 16 pixels.

use std::path::PathBuf;
use std::{env, fs};

use x11rb::connection::Connection;
use x11rb::protocol::render::{ConnectionExt as _, PictType};
use x11rb::protocol::xproto::{ConnectionExt as _, CreateGCAux, Cursor, ImageFormat, Window};
use x11rb::rust_connection::RustConnection;

/// Premultiplied ARGB pixels, one `u32` each.
struct Arrow {
    width: u16,
    height: u16,
    hot: (u16, u16),
    pixels: Vec<u32>,
}

pub(crate) fn themed(conn: &RustConnection, root: Window) -> crate::AnyResult<Cursor> {
    let size = 24 * crate::scale::gdk_scale();
    let arrow = theme_arrow(size).unwrap_or_else(|| drawn(size));
    let formats = conn.render_query_pict_formats()?.reply()?;
    let format = formats.formats.iter().find(|f| {
        let d = f.direct;
        f.type_ == PictType::DIRECT && f.depth == 32 && d.alpha_mask == 255 && d.alpha_shift == 24
            && d.red_shift == 16 && d.green_shift == 8 && d.blue_shift == 0
    }).ok_or("no ARGB pictures")?.id;
    let (pixmap, gc, picture, cursor) = (conn.generate_id()?, conn.generate_id()?, conn.generate_id()?, conn.generate_id()?);
    let lsb = conn.setup().image_byte_order == x11rb::protocol::xproto::ImageOrder::LSB_FIRST;
    let data: Vec<u8> = arrow.pixels.iter().flat_map(|p| if lsb { p.to_le_bytes() } else { p.to_be_bytes() }).collect();
    conn.create_pixmap(32, pixmap, root, arrow.width, arrow.height)?;
    conn.create_gc(gc, pixmap, &CreateGCAux::new())?;
    conn.put_image(ImageFormat::Z_PIXMAP, pixmap, gc, arrow.width, arrow.height, 0, 0, 0, 32, &data)?;
    conn.render_create_picture(picture, pixmap, format, &Default::default())?;
    let made = conn.render_create_cursor(cursor, picture, arrow.hot.0, arrow.hot.1)?.check();
    conn.render_free_picture(picture)?;
    conn.free_gc(gc)?;
    conn.free_pixmap(pixmap)?;
    made?;
    Ok(cursor)
}

/// The arrow of the chosen theme, of those it builds on, or of Adwaita.
fn theme_arrow(size: u32) -> Option<Arrow> {
    let home = PathBuf::from(env::var_os("HOME").unwrap_or_default());
    let dirs = [home.join(".local/share/icons"), home.join(".icons"), "/usr/share/icons".into(), "/usr/share/pixmaps".into()];
    let mut themes = vec![env::var("XCURSOR_THEME").unwrap_or_else(|_| "default".into()), "Adwaita".into()];
    let mut next = 0;
    while next < themes.len().min(12) {
        let theme = themes[next].clone();
        next += 1;
        for dir in dirs.iter().map(|dir| dir.join(&theme)) {
            for name in ["cursors/default", "cursors/left_ptr"] {
                if let Some(arrow) = fs::read(dir.join(name)).ok().and_then(|file| parse(&file, size)) { return Some(arrow); }
            }
            let index = fs::read_to_string(dir.join("index.theme")).unwrap_or_default();
            let parents = index.lines().find_map(|line| line.strip_prefix("Inherits")?.trim_start().strip_prefix('='));
            for parent in parents.unwrap_or_default().split([',', ';']).map(str::trim).filter(|p| !p.is_empty()) {
                if !themes.iter().any(|known| known == parent) { themes.insert(next, parent.into()); }
            }
        }
    }
    None
}

/// The image nearest to `size` in an Xcursor file.
fn parse(file: &[u8], size: u32) -> Option<Arrow> {
    let word = |at: usize| Some(u32::from_le_bytes(file.get(at..at.checked_add(4)?)?.try_into().ok()?));
    if file.get(..4)? != b"Xcur" { return None; }
    let toc = word(4)? as usize;
    let at = (0..(word(12)? as usize).min(4096))
        .map_while(|i| Some((word(toc + i * 12)?, word(toc + i * 12 + 4)?, word(toc + i * 12 + 8)?)))
        .filter(|entry| entry.0 == 0xfffd_0002)
        .min_by_key(|entry| entry.1.abs_diff(size))?.2 as usize;
    let (width, height) = (word(at + 16)?, word(at + 20)?);
    let hot = (word(at + 24)?, word(at + 28)?);
    if !(1..=512).contains(&width) || !(1..=512).contains(&height) || hot.0 >= width || hot.1 >= height { return None; }
    let pixels = (0..(width * height) as usize).map(|i| word(at + 36 + i * 4)).collect::<Option<_>>()?;
    Some(Arrow { width: width as u16, height: height as u16, hot: (hot.0 as u16, hot.1 as u16), pixels })
}

/// A black arrow with a white edge, for systems without any cursor theme.
fn drawn(size: u32) -> Arrow {
    const SHAPE: [(f32, f32); 7] = [(2.0, 1.0), (2.0, 18.0), (6.0, 14.4), (8.8, 20.6), (11.4, 19.4), (8.7, 13.4), (14.2, 13.4)];
    let unit = size as f32 / 24.0;
    let edges = || SHAPE.iter().zip(SHAPE.iter().cycle().skip(1));
    let inside = |x: f32, y: f32| edges().filter(|(a, b)| (a.1 > y) != (b.1 > y) && x < (b.0 - a.0) * (y - a.1) / (b.1 - a.1) + a.0).count() % 2 == 1;
    let near = |x: f32, y: f32| edges().any(|(a, b)| {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let t = (((x - a.0) * dx + (y - a.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
        (x - a.0 - t * dx).hypot(y - a.1 - t * dy) < 1.0
    });
    let pixels = (0..size * size).map(|i| {
        let (mut cover, mut white) = (0, 0);
        for s in 0..16 {
            let x = ((i % size) as f32 + (s % 4) as f32 / 4.0 + 0.125) / unit;
            let y = ((i / size) as f32 + (s / 4) as f32 / 4.0 + 0.125) / unit;
            if near(x, y) { white += 1; cover += 1; } else if inside(x, y) { cover += 1; }
        }
        let (a, w) = (cover * 255 / 16, white * 255 / 16);
        a << 24 | w << 16 | w << 8 | w
    }).collect();
    let hot = ((2.0 * unit) as u16, unit as u16);
    Arrow { width: size as u16, height: size as u16, hot, pixels }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nearest_size_is_read_and_broken_files_are_refused() {
        let mut file = b"Xcur".to_vec();
        let words = |file: &mut Vec<u8>, list: &[u32]| list.iter().for_each(|w| file.extend(w.to_le_bytes()));
        words(&mut file, &[16, 1, 2, 0xfffd_0002, 24, 40, 0xfffd_0002, 48, 80]);
        words(&mut file, &[36, 0xfffd_0002, 24, 1, 1, 1, 0, 0, 0, 7]);
        words(&mut file, &[36, 0xfffd_0002, 48, 1, 2, 1, 1, 0, 0, 8, 9]);
        assert_eq!(parse(&file, 24).unwrap().pixels, [7]);
        let big = parse(&file, 72).unwrap();
        assert_eq!((big.width, big.hot, big.pixels), (2, (1, 0), vec![8, 9]));
        file.pop();
        assert!(parse(&file, 48).is_none());
        assert!(parse(b"Xcur", 24).is_none());
    }

    #[test]
    fn the_drawn_arrow_covers_its_hot_spot() {
        for size in [24, 48, 72] {
            let arrow = drawn(size);
            assert!(arrow.pixels[usize::from(arrow.hot.1) * size as usize + usize::from(arrow.hot.0)] >> 24 > 100);
        }
    }
}
