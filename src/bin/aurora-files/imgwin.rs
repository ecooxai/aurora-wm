//! State and rendering for the standalone image viewer window that opens
//! to the right of the file list: zoom at pointer, pan, rotate, flip, crop.

use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::canvas::{Canvas, Color, MINT_DARK};

pub const FOOTER_H: i32 = 43;
pub const IMG_TOP_BAR: i32 = crate::media_controls::CONTROL_H;
/// Dark navy backdrop behind the image.
pub const IMG_BACKDROP: Color = Color::rgb(21, 39, 66);

pub struct ImgState {
    pub path: PathBuf,
    pub pixels: (u16, u16),
    /// Current (possibly rotated/flipped/cropped) full-resolution image.
    pub img: image::RgbaImage,
    pub error: Option<String>,
    file_size: Option<u64>,
    format: Option<image::ImageFormat>,
    source: (u32, u32),
    /// Absolute scale: screen pixels per image pixel.
    pub zoom: f32,
    pub zoom_feedback: crate::media_controls::ZoomFeedback,
    pub zoom_stops: crate::media_controls::ZoomStops,
    /// Top-left corner of the drawn image, in window coordinates.
    pub origin: (f32, f32),
    /// True once the user zoomed manually (disables auto-refit on resize).
    pub user_zoomed: bool,
    /// True after an explicit Fit: resizing keeps filling the window.
    pub fitted: bool,
    pub menu_open: bool,
    pub controls: bool,
    pub press: Option<(i32, i32)>,
    pub gesture: crate::media_controls::Gesture,
    /// Right-click context menu, anchored at (x, y).
    pub ctx_menu: Option<(i32, i32)>,
    pub crop_mode: bool,
    /// Crop selection drag: (start_x, start_y, cur_x, cur_y) window coords.
    pub crop_drag: Option<(i32, i32, i32, i32)>,
    /// Last pointer position while panning with the left button.
    pub panning: Option<(i32, i32)>,
    pub status: String,
}

impl ImgState {
    pub fn open(path: &Path) -> Self {
        let mut file_size = None;
        let mut format = None;
        let decoded = (|| -> image::ImageResult<_> {
            let file = std::fs::File::open(path)?;
            file_size = file.metadata().ok().map(|m| m.len());
            let reader = image::ImageReader::new(BufReader::new(file)).with_guessed_format()?;
            format = reader.format();
            reader.decode()
        })();
        let (img, error) = match decoded {
            Ok(img) => (img.to_rgba8(), None),
            Err(err) => (image::RgbaImage::new(1, 1), Some(err.to_string())),
        };
        Self {
            path: path.to_path_buf(),
            pixels: (0, 0),
            source: img.dimensions(),
            format,
            file_size,
            img,
            error,
            zoom: 1.0,
            zoom_feedback: Default::default(),
            zoom_stops: Default::default(),
            origin: (0.0, 0.0),
            user_zoomed: false,
            fitted: false,
            menu_open: false,
            controls: true,
            press: None,
            gesture: Default::default(),
            ctx_menu: None,
            crop_mode: false,
            crop_drag: None,
            panning: None,
            status: String::new(),
        }
    }

    /// Bottom of the interactive picture; the footer intercepts pointer input
    /// but never occupies any of the picture's fitted pixel area.
    pub fn media_height(&self, height: i32) -> i32 {
        (height - if self.controls { FOOTER_H } else { 0 }).max(0)
    }

    pub fn hide_on_picture(&mut self) -> bool {
        std::mem::replace(&mut self.controls, false)
    }

    pub fn draw_details(&self, canvas: &mut Canvas, font: &rusttype::Font<'static>) {
        use crate::media_controls::{DisplayGeometry, OVERLAY, draw_detail, file_summary};
        if !self.controls { return; }
        let top = self.media_height(i32::from(canvas.height));
        canvas.draw_rect(0, top, i32::from(canvas.width), FOOTER_H, OVERLAY);
        let fg = Color::rgb(250, 250, 250);
        let detail = Color::rgb(239, 242, 244);
        let format = self.format.map(|f| format!("{f:?}").to_ascii_uppercase())
            .unwrap_or_else(|| "Unknown format".into());
        let geometry = DisplayGeometry::at_scale(self.img.dimensions(), f64::from(self.zoom));
        let zoom = if self.error.is_some() { "Fit".into() } else { geometry.zoom_label(!self.fitted) };
        let summary = file_summary(&zoom, &format, self.file_size, &self.path);
        draw_detail(canvas, font, &summary, 10, top + 4, fg);
        let dimensions = geometry.dimensions(self.source, canvas.width);
        let second = if let Some(error) = &self.error {
            error.clone()
        } else if self.status.is_empty() {
            dimensions
        } else {
            format!("{} · {dimensions}", self.status)
        };
        draw_detail(canvas, font, &second, 10, top + 22, detail);
    }

    pub fn resize(&mut self, pixels: (u16, u16)) -> (u16, u16) {
        self.pixels = pixels;
        let units = (crate::media_controls::ui_len(pixels.0), crate::media_controls::ui_len(pixels.1));
        if self.user_zoomed {
            self.zoom_stops.clear();
            self.gesture.rebase_pinch(self.zoom);
        } else if self.fitted {
            self.fit(i32::from(units.0), i32::from(units.1));
        } else {
            self.default_view(i32::from(units.0), i32::from(units.1));
        }
        units
    }

    /// Show the image at 100% when it fits the window, else at 50% or 20%, and
    /// fitted when even that is too big.
    pub fn default_view(&mut self, win_w: i32, win_h: i32) {
        self.fit(win_w, win_h);
        if let Some(zoom) = [1., 0.5, 0.2].into_iter().find(|zoom| *zoom <= self.zoom) {
            // `fit` centred it: scale about that centre.
            let half = |pixels: u32| pixels as f32 / 4. * (self.zoom - zoom);
            self.origin.0 += half(self.img.width());
            self.origin.1 += half(self.img.height());
            self.zoom = zoom;
            self.gesture.rebase_pinch(zoom);
            self.fitted = false;
        }
    }

    /// Fit and center the image using the entire physical window, behind its overlays.
    pub fn fit(&mut self, win_w: i32, win_h: i32) {
        let (iw, ih) = (self.img.width() as f32, self.img.height() as f32);
        let vw = if self.pixels.0 == 0 { win_w.max(1) as f32 } else { f32::from(self.pixels.0) / 2. };
        let vh = if self.pixels.1 == 0 { win_h.max(1) as f32 } else { f32::from(self.pixels.1) / 2. };
        self.zoom = (2.0 * vw / iw).min(2.0 * vh / ih);
        self.zoom_stops.clear();
        self.gesture.rebase_pinch(self.zoom);
        let sw = iw * self.zoom / 2.;
        let sh = ih * self.zoom / 2.;
        self.origin = ((vw - sw) / 2.0, (vh - sh) / 2.0);
        self.user_zoomed = false;
        self.fitted = true;
    }

    /// Explicit Fit/Reset shares zoom feedback; initial fit and resize stay quiet.
    pub fn fit_from_input(&mut self, win_w: i32, win_h: i32) {
        let before = self.zoom;
        self.fit(win_w, win_h);
        self.zoom_feedback.changed(before, self.zoom, Instant::now());
    }

    pub fn step_at(&mut self, mx: i32, my: i32, direction: i32) -> bool {
        let now = Instant::now();
        let next = self.zoom_stops.step(self.zoom, direction, now);
        self.gesture.rebase_pinch(next);
        if next != self.zoom {
            self.zoom_at(mx, my, next);
            true
        } else {
            self.zoom_stops.held_direction(self.zoom, now) == Some(direction > 0)
                && self.zoom_feedback.refresh(now)
        }
    }

    pub fn original_size(&mut self, mx: i32, my: i32) {
        self.zoom_stops.clear();
        self.gesture.rebase_pinch(1.);
        self.zoom_at(mx, my, 1.);
    }

    /// Keep the source point beneath the gesture center fixed.
    pub fn zoom_at(&mut self, mx: i32, my: i32, new_zoom: f32) {
        self.zoom_feedback.changed(self.zoom, new_zoom, Instant::now());
        let ratio = new_zoom / self.zoom;
        self.origin.0 = mx as f32 - (mx as f32 - self.origin.0) * ratio;
        self.origin.1 = my as f32 - (my as f32 - self.origin.1) * ratio;
        self.zoom = new_zoom;
        self.user_zoomed = true;
        self.fitted = false;
    }

    pub fn pan(&mut self, dx: i32, dy: i32) {
        self.origin.0 += dx as f32;
        self.origin.1 += dy as f32;
    }

    /// Whether the image (at current zoom) overflows the view area.
    pub fn overflows(&self, win_w: i32, win_h: i32) -> bool {
        let sw = self.img.width() as f32 * self.zoom / 2.;
        let sh = self.img.height() as f32 * self.zoom / 2.;
        sw > win_w as f32 || sh > win_h as f32
    }

    pub fn rotate90(&mut self, win_w: i32, win_h: i32) {
        self.img = image::imageops::rotate90(&self.img);
        self.default_view(win_w, win_h);
        self.status = "Rotated 90".into();
    }

    pub fn flip_horizontal(&mut self) {
        image::imageops::flip_horizontal_in_place(&mut self.img);
        self.status = "Flipped horizontally".into();
    }

    pub fn flip_vertical(&mut self) {
        image::imageops::flip_vertical_in_place(&mut self.img);
        self.status = "Flipped vertically".into();
    }

    /// Apply the current crop selection (window coords) to the image.
    pub fn apply_crop(&mut self, win_w: i32, win_h: i32) {
        let Some((x0, y0, x1, y1)) = self.crop_drag.take() else {
            return;
        };
        let zoom = self.zoom / 2.;
        let sx0 = ((x0.min(x1) as f32 - self.origin.0) / zoom).floor().max(0.0) as u32;
        let sy0 = ((y0.min(y1) as f32 - self.origin.1) / zoom).floor().max(0.0) as u32;
        let sx1 = (((x0.max(x1)) as f32 - self.origin.0) / zoom)
            .ceil()
            .clamp(0.0, self.img.width() as f32) as u32;
        let sy1 = (((y0.max(y1)) as f32 - self.origin.1) / zoom)
            .ceil()
            .clamp(0.0, self.img.height() as f32) as u32;
        self.crop_mode = false;
        if sx1 <= sx0 + 1 || sy1 <= sy0 + 1 {
            self.status = "Crop selection too small".into();
            return;
        }
        self.img =
            image::imageops::crop_imm(&self.img, sx0, sy0, sx1 - sx0, sy1 - sy0).to_image();
        self.default_view(win_w, win_h);
        self.status = format!("Cropped to {} x {} px", sx1 - sx0, sy1 - sy0);
    }

    /// Render the image area (nearest-neighbour sampling) into the canvas.
    pub fn render(&self, c: &mut Canvas) {
        let w = i32::from(c.width);
        let h = i32::from(c.height);
        c.draw_rect(0, 0, w, h, IMG_BACKDROP);
        if self.error.is_some() {
            return;
        }
        let iw = self.img.width() as i32;
        let ih = self.img.height() as i32;
        let zoom = self.zoom;
        let (left, top) = (self.origin.0 * 2., self.origin.1 * 2.);
        let col_map: Vec<i32> = (0..i32::from(c.pw))
            .map(|x| ((x as f32 - left) / zoom).floor() as i32)
            .collect();
        for y in 0..(h * 2).min(i32::from(c.ph)) {
            let sy = ((y as f32 - top) / zoom).floor() as i32;
            if !(0..ih).contains(&sy) { continue; }
            for (x, &sx) in col_map.iter().enumerate() {
                if !(0..iw).contains(&sx) { continue; }
                let pixel = self.img.get_pixel(sx as u32, sy as u32);
                c.blend_phys(x as i32, y, Color::rgba(pixel[0], pixel[1], pixel[2], pixel[3]));
            }
        }
        // Crop selection overlay.
        if let Some((x0, y0, x1, y1)) = self.crop_drag {
            let rx = x0.min(x1);
            let ry = y0.min(y1);
            let rw = (x1 - x0).abs();
            let rh = (y1 - y0).abs();
            c.draw_rect(rx, ry, rw, rh, Color::rgba(116, 213, 198, 60));
            c.draw_rect(rx, ry, rw, 2, MINT_DARK);
            c.draw_rect(rx, ry + rh - 2, rw, 2, MINT_DARK);
            c.draw_rect(rx, ry, 2, rh, MINT_DARK);
            c.draw_rect(rx + rw - 2, ry, 2, rh, MINT_DARK);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fractional_fit_stops_at_source_size_and_explicit_positioning_releases_it() {
        let path = std::env::temp_dir().join(format!("aurora-stop-{}.png", std::process::id()));
        image::RgbaImage::new(100, 40).save(&path).unwrap();
        let mut state = ImgState::open(&path);
        state.resize((95, 80));
        state.fit_from_input(48, 40);
        assert_eq!(state.zoom, 0.95);
        state.step_at(12, 9, 1);
        assert_eq!(state.zoom, 1.);
        let origin = state.origin;
        assert!(!state.step_at(12, 9, 1));
        assert_eq!((state.zoom, state.origin), (1., origin));
        state.original_size(12, 9);
        state.step_at(12, 9, 1);
        assert_eq!(state.zoom, 1.1);
        state.step_at(12, 9, -1);
        state.fit_from_input(48, 40);
        assert_eq!(state.zoom, 0.95);
        state.step_at(12, 9, 1);
        assert_eq!(state.zoom, 1.);
        state.resize((110, 80));
        state.step_at(12, 9, 1);
        assert_eq!(state.zoom, 1.1);
        let mut reopened = ImgState::open(&path);
        std::fs::remove_file(path).unwrap();
        reopened.resize((100, 80));
        reopened.step_at(12, 9, 1);
        assert_eq!(reopened.zoom, 1.1);
    }

    #[test]
    fn opens_at_full_half_or_a_fifth_and_centred() {
        let path = std::env::temp_dir().join(format!("aurora-default-{}.png", std::process::id()));
        image::RgbaImage::new(1000, 400).save(&path).unwrap();
        let mut state = ImgState::open(&path);
        std::fs::remove_file(path).unwrap();
        for (width, zoom) in [(1200, 1.), (1000, 1.), (999, 0.5), (499, 0.2), (150, 0.15)] {
            state.fitted = false;
            state.resize((width, 900));
            assert_eq!(state.zoom, zoom);
            let centre = state.origin.0 + 1000. * zoom / 4.;
            assert!((centre - f32::from(width) / 4.).abs() < 0.01);
        }
    }

    #[test]
    fn header_format_survives_a_mismatched_extension_and_edits() {
        let dir = std::env::temp_dir().join(format!("aurora-image-probe-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("wrong-extension.jpg");
        let image = image::RgbaImage::new(100, 40);
        image.save_with_format(&path, image::ImageFormat::Png).unwrap();
        let bytes = std::fs::metadata(&path).unwrap().len();
        let mut state = ImgState::open(&path);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
        assert!(state.error.is_none());
        assert!(!state.zoom_feedback.visible(Instant::now()));
        assert_eq!(state.format, Some(image::ImageFormat::Png));
        assert_eq!(state.file_size, Some(bytes));
        assert_eq!(state.source, (100, 40));
        state.fit(40, 53);
        assert!((state.zoom - 0.8).abs() < 0.001);
        assert!(!state.zoom_feedback.visible(Instant::now()));
        let fitted = (state.origin, state.zoom);
        assert!(state.hide_on_picture());
        assert!(!state.hide_on_picture());
        assert!(!state.controls);
        state.controls = true;
        assert_eq!((state.origin, state.zoom), fitted);
        state.controls = false;
        state.zoom_at(20, 20, 1.);
        assert!(state.zoom_feedback.visible(Instant::now()));
        assert!(!state.controls);
        state.zoom_feedback.clear();
        state.pan(4, 5);
        assert!(!state.zoom_feedback.visible(Instant::now()));
        state.fit_from_input(40, 53);
        assert!(state.zoom_feedback.visible(Instant::now()));
        assert!(!state.controls);
        state.zoom_feedback.clear();
        state.fit_from_input(40, 53);
        assert!(!state.zoom_feedback.visible(Instant::now()));
        state.resize((160, 160)); // an explicit Fit stays fitted
        assert_eq!(state.zoom, 1.6);
        assert!(!state.zoom_feedback.visible(Instant::now()));
        state.pixels = (0, 0);
        state.fit(100, 100);
        assert_eq!(state.zoom, 2.0);
        state.rotate90(80, 63);
        assert_eq!(state.img.dimensions(), (40, 100));
        assert_eq!(state.source, (100, 40));

        // Three distinct source columns must remain three device pixels under
        // an independently doubled control lattice, including an odd-sized X window.
        state.img = image::RgbaImage::from_fn(3, 1, |x, _| image::Rgba([x as u8 + 1, 0, 0, 255]));
        state.controls = false;
        state.zoom = 1.;
        state.origin = (0., 0.);
        let mut canvas = Canvas::viewer(5, 3, IMG_BACKDROP);
        state.render(&mut canvas);
        assert_eq!((canvas.width, canvas.height, canvas.pw, canvas.ph), (3, 2, 5, 3));
        assert_eq!((canvas.data[2], canvas.data[6], canvas.data[10]), (1, 2, 3));
    }
}
