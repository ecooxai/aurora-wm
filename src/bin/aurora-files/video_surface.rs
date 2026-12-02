//! Display FFmpeg's latest BGR0 frame in the existing native video child.
//! The source pixmap stays at decode resolution. X Render samples only the
//! visible viewport, even when the user zooms a large original to 4000%.
use super::{AnyResult, Canvas};
use super::media_controls::DisplayGeometry;
use super::video_backend::VideoFrame;
use std::borrow::Cow;
use x11rb::connection::Connection;
use x11rb::image::{BitsPerPixel, Image, ImageOrder, ScanlinePad};
use x11rb::protocol::render::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{ConnectionExt as _, CreateGCAux, Gcontext, Pixmap, Rectangle, Window};
use x11rb::rust_connection::RustConnection;

/// The ordinary 500px preview remains below the 720p decode tier. Request
/// the higher tier once when the displayed source needs its extra samples.
pub(super) fn needs_full_hd(view: (u16, u16), original: (u32, u32), zoom: Option<f32>) -> bool {
    let w = f64::from(original.0.max(1));
    let h = f64::from(original.1.max(1));
    let tier = (1280.0 / w.max(h))
        .min((921_600.0 / (w * h)).sqrt())
        .min(1.0);
    let shown = zoom
        .map(f64::from)
        .unwrap_or_else(|| (f64::from(view.0) / w).min(f64::from(view.1) / h));
    tier < 1.0 && shown > tier * 1.10
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Viewport {
    x: i16,
    y: i16,
    width: u16,
    height: u16,
    source_x: f64,
    source_y: f64,
    dx: f64,
    dy: f64,
}
/// Unclipped device-pixel extent. Painting and the viewer's status row share
/// the same aspect ratio, centering scale and integer rounding at all DPI levels.
pub(super) fn display_geometry(
    view: (u16, u16),
    original: (u32, u32),
    physical_zoom: Option<f32>,
) -> DisplayGeometry {
    let ow = f64::from(original.0.max(1));
    let oh = f64::from(original.1.max(1));
    let scale = physical_zoom.map(f64::from).unwrap_or_else(|| {
        (f64::from(view.0.max(1)) / ow).min(f64::from(view.1.max(1)) / oh)
    });
    DisplayGeometry::at_scale(original, scale)
}

fn viewport(
    view: (u16, u16),
    original: (u32, u32),
    decoded: (u16, u16),
    physical_zoom: Option<f32>,
) -> Viewport {
    let vw = f64::from(view.0.max(1));
    let vh = f64::from(view.1.max(1));
    let (width, height) = display_geometry(view, original, physical_zoom).size;
    let (width, height) = (width as f64, height as f64);
    let dx = f64::from(decoded.0) / width;
    let dy = f64::from(decoded.1) / height;
    Viewport {
        x: ((vw - width).max(0.0) / 2.0).floor() as i16,
        y: ((vh - height).max(0.0) / 2.0).floor() as i16,
        width: width.min(vw) as u16,
        height: height.min(vh) as u16,
        source_x: (width - vw).max(0.0) * 0.5 * dx,
        source_y: (height - vh).max(0.0) * 0.5 * dy,
        dx,
        dy,
    }
}
fn put(
    conn: &RustConnection,
    id: u32,
    gc: Gcontext,
    depth: u8,
    w: u16,
    h: u16,
    pixels: &[u8],
    x: i16,
    y: i16,
) -> AnyResult<()> {
    Image::new(
        w,
        h,
        ScanlinePad::Pad32,
        depth,
        BitsPerPixel::B32,
        ImageOrder::LsbFirst,
        Cow::Borrowed(pixels),
    )?
    .put(conn, id, gc, x, y)?;
    Ok(())
}
struct Source {
    width: u16,
    height: u16,
    pixmap: Pixmap,
    picture: render::Picture,
    gc: Gcontext,
}
impl Source {
    fn new(
        conn: &RustConnection,
        window: Window,
        format: render::Pictformat,
        depth: u8,
        w: u16,
        h: u16,
    ) -> AnyResult<Self> {
        let pixmap = conn.generate_id()?;
        let gc = conn.generate_id()?;
        let picture = conn.generate_id()?;
        conn.create_pixmap(depth, pixmap, window, w, h)?.check()?;
        if let Err(err) = conn
            .create_gc(gc, pixmap, &CreateGCAux::new().graphics_exposures(0))?
            .check()
        {
            let _ = conn.free_pixmap(pixmap);
            return Err(err.into());
        }
        if let Err(err) = conn
            .render_create_picture(picture, pixmap, format, &render::CreatePictureAux::new())?
            .check()
        {
            let _ = conn.free_gc(gc);
            let _ = conn.free_pixmap(pixmap);
            return Err(err.into());
        }
        Ok(Self {
            width: w,
            height: h,
            pixmap,
            picture,
            gc,
        })
    }
    fn release(self, conn: &RustConnection) {
        let _ = conn.render_free_picture(self.picture);
        let _ = conn.free_gc(self.gc);
        let _ = conn.free_pixmap(self.pixmap);
    }
}
struct RenderSurface {
    destination: render::Picture,
    destination_format: render::Pictformat,
    format: render::Pictformat,
    argb: render::Pictformat,
    source: Option<Source>,
}
impl RenderSurface {
    fn new(conn: &RustConnection, window: Window) -> AnyResult<Self> {
        let visual = conn.get_window_attributes(window)?.reply()?.visual;
        let formats = conn.render_query_pict_formats()?.reply()?;
        let destination_format = formats
            .screens
            .iter()
            .flat_map(|s| &s.depths)
            .flat_map(|d| &d.visuals)
            .find(|entry| entry.visual == visual)
            .ok_or("No X Render destination format")?
            .format;
        let format = formats
            .formats
            .iter()
            .find(|p| {
                p.depth == 24
                    && p.direct.red_shift == 16
                    && p.direct.green_shift == 8
                    && p.direct.blue_shift == 0
                    && p.direct.red_mask == 255
                    && p.direct.green_mask == 255
                    && p.direct.blue_mask == 255
                    && p.direct.alpha_mask == 0
            })
            .ok_or("No X Render BGR0 source format")?
            .id;
        let argb = formats.formats.iter().find(|p| {
            p.depth == 32 && p.direct.red_shift == 16 && p.direct.green_shift == 8
                && p.direct.blue_shift == 0 && p.direct.alpha_shift == 24
                && [p.direct.red_mask, p.direct.green_mask, p.direct.blue_mask, p.direct.alpha_mask] == [255; 4]
        }).ok_or("No X Render ARGB32 overlay format")?.id;
        let destination = conn.generate_id()?;
        conn.render_create_picture(
            destination,
            window,
            destination_format,
            &render::CreatePictureAux::new(),
        )?
        .check()?;
        Ok(Self {
            destination,
            destination_format,
            format,
            argb,
            source: None,
        })
    }
    fn upload(
        &mut self,
        conn: &RustConnection,
        window: Window,
        frame: &VideoFrame,
    ) -> AnyResult<()> {
        if !self
            .source
            .as_ref()
            .is_some_and(|s| (s.width, s.height) == (frame.width, frame.height))
        {
            let new = Source::new(conn, window, self.format, 24, frame.width, frame.height)?;
            conn.render_set_picture_filter(new.picture, b"bilinear", &[])?;
            if let Some(old) = self.source.replace(new) {
                old.release(conn);
            }
        }
        let src = self.source.as_ref().unwrap();
        put(
            conn,
            src.pixmap,
            src.gc,
            24,
            src.width,
            src.height,
            &frame.pixels,
            0,
            0,
        )
    }
    fn paint(&self, conn: &RustConnection, v: Viewport, set_transform: bool) -> AnyResult<()> {
        let Some(src) = &self.source else {
            return Ok(());
        };
        if set_transform {
            let fixed = |v: f64| (v * 65536.0).round() as i32;
            conn.render_set_picture_transform(
                src.picture,
                render::Transform {
                    matrix11: fixed(v.dx),
                    matrix12: 0,
                    matrix13: fixed(v.source_x),
                    matrix21: 0,
                    matrix22: fixed(v.dy),
                    matrix23: fixed(v.source_y),
                    matrix31: 0,
                    matrix32: 0,
                    matrix33: 65536,
                },
            )?;
        }
        conn.render_composite(
            render::PictOp::SRC,
            src.picture,
            0u32,
            self.destination,
            0,
            0,
            0,
            0,
            v.x,
            v.y,
            v.width,
            v.height,
        )?;
        Ok(())
    }
}
/// Two small buffers per overlay, independent of the video resolution. The
/// mask changes only with UI state. The target is fully composed before its
/// pixels reach the window, so the undecorated frame never flashes through.
struct OverlayBuffers { mask: Source, target: Source }

pub(super) struct VideoOverlay {
    pub window: Window,
    buffers: Option<OverlayBuffers>,
    software: Option<Canvas>,
}

impl VideoOverlay {
    pub fn new(window: Window) -> Self {
        Self { window, buffers: None, software: None }
    }

    pub fn release(&mut self, conn: &RustConnection) {
        if let Some(b) = self.buffers.take() {
            b.mask.release(conn);
            b.target.release(conn);
        }
    }

    fn upload(&mut self, conn: &RustConnection, render: &RenderSurface, depth: u8, c: &Canvas) -> AnyResult<()> {
        let size = (c.pw, c.ph);
        if self.buffers.as_ref().map(|b| (b.mask.width, b.mask.height)) != Some(size) {
            let mask = Source::new(conn, self.window, render.argb, 32, c.pw, c.ph)?;
            let target = match Source::new(conn, self.window, render.destination_format, depth, c.pw, c.ph) {
                Ok(target) => target,
                Err(err) => { mask.release(conn); return Err(err); }
            };
            self.release(conn);
            self.buffers = Some(OverlayBuffers { mask, target });
        }
        let mask = &self.buffers.as_ref().unwrap().mask;
        put(conn, mask.pixmap, mask.gc, 32, c.pw, c.ph, &c.data, 0, 0)
    }
}

/// The part of a small overlay which intersects the media, in overlay coordinates.
fn picture_intersection(v: Viewport, origin: (i32, i32), size: (u16, u16)) -> Option<Rectangle> {
    let x = i32::from(v.x) - origin.0;
    let y = i32::from(v.y) - origin.1;
    let left = x.max(0);
    let top = y.max(0);
    let width = (x + i32::from(v.width)).min(i32::from(size.0)) - left;
    let height = (y + i32::from(v.height)).min(i32::from(size.1)) - top;
    (width > 0 && height > 0).then_some(Rectangle {
        x: left as i16, y: top as i16, width: width as u16, height: height as u16,
    })
}

enum Storage {
    Server(RenderSurface),
    Software {
        frame: Option<VideoFrame>,
        strip: Vec<u8>,
    },
}
pub(super) struct VideoSurface {
    window: Window,
    gc: Gcontext,
    depth: u8,
    storage: Storage,
    decoded: Option<(u16, u16)>,
    previous: Option<Viewport>,
    dirty: bool,
    last_serial: Option<u64>,
}
impl VideoSurface {
    pub fn new(conn: &RustConnection, window: Window, gc: Gcontext, depth: u8) -> Self {
        let storage = RenderSurface::new(conn, window)
            .map(Storage::Server)
            .unwrap_or_else(|_| Storage::Software {
                frame: None,
                strip: Vec::new(),
            });
        Self {
            window,
            gc,
            depth,
            storage,
            decoded: None,
            previous: None,
            dirty: true,
            last_serial: None,
        }
    }
    pub fn invalidate(&mut self) {
        self.dirty = true;
    }
    pub fn update(
        &mut self,
        conn: &RustConnection,
        frame: Option<VideoFrame>,
        view: (u16, u16),
        original: Option<(u32, u32)>,
        zoom: Option<f32>,
    ) -> AnyResult<bool> {
        let frame = frame.filter(|frame| self.last_serial != Some(frame.serial));
        let changed = frame.is_some();
        if let Some(frame) = frame {
            let dims = (frame.width, frame.height);
            if dims.0 == 0
                || dims.1 == 0
                || frame.pixels.len() != usize::from(dims.0) * usize::from(dims.1) * 4
            {
                return Err("Invalid decoded frame dimensions".into());
            }
            if self.decoded != Some(dims) {
                self.previous = None;
            }
            self.decoded = Some(dims);
            self.last_serial = Some(frame.serial);
            match &mut self.storage {
                Storage::Server(render) => render.upload(conn, self.window, &frame)?,
                Storage::Software {
                    frame: retained, ..
                } => *retained = Some(frame),
            }
        }
        let Some(decoded) = self.decoded else {
            return Ok(false);
        };
        let original = original.unwrap_or((u32::from(decoded.0), u32::from(decoded.1)));
        let v = viewport(view, original, decoded, zoom);
        let geometry_changed = self.previous != Some(v);
        if !changed && !geometry_changed && !self.dirty {
            return Ok(false);
        }
        if geometry_changed || self.dirty {
            conn.clear_area(false, self.window, 0, 0, 0, 0)?;
        }
        match &mut self.storage {
            Storage::Server(render) => render.paint(conn, v, geometry_changed)?,
            Storage::Software {
                frame: Some(frame),
                strip,
            } => {
                // An X11 server without RENDER still needs only 32 output rows
                // of scratch memory, regardless of zoom or monitor resolution.
                let width = usize::from(v.width);
                strip.resize(width * 32 * 4, 0);
                for first in (0..v.height).step_by(32) {
                    let rows = (v.height - first).min(32);
                    for row in 0..rows {
                        let sy = (v.source_y + (f64::from(first + row) + 0.5) * v.dy) as usize;
                        let offset =
                            sy.min(usize::from(frame.height) - 1) * usize::from(frame.width) * 4;
                        for x in 0..width {
                            let sx = (v.source_x + (x as f64 + 0.5) * v.dx) as usize;
                            let src = offset + sx.min(usize::from(frame.width) - 1) * 4;
                            let dest = (usize::from(row) * width + x) * 4;
                            strip[dest..dest + 4].copy_from_slice(&frame.pixels[src..src + 4]);
                        }
                    }
                    put(
                        conn,
                        self.window,
                        self.gc,
                        self.depth,
                        v.width,
                        rows,
                        &strip[..width * usize::from(rows) * 4],
                        v.x,
                        v.y.saturating_add(first as i16),
                    )?;
                }
            }
            Storage::Software { frame: None, .. } => {}
        }
        self.previous = Some(v);
        self.dirty = false;
        Ok(true)
    }
    /// Composite the retained, premultiplied UI over the *current* picture,
    /// never over a previous overlay. On X Render the mask and frame stay on
    /// the server, and unchanged UI generates no pixel transfers during play.
    pub fn paint_overlay(
        &mut self, conn: &RustConnection, overlay: &mut VideoOverlay,
        origin: (i32, i32), update: Option<Canvas>,
    ) -> AnyResult<()> {
        match &mut self.storage {
            Storage::Server(render) => {
                if let Some(c) = update { overlay.upload(conn, render, self.depth, &c)?; }
                let Some(b) = &overlay.buffers else { return Ok(()); };
                let full = Rectangle { x: 0, y: 0, width: b.mask.width, height: b.mask.height };
                let intersection = self.previous.and_then(|v| picture_intersection(v, origin, (full.width, full.height)));
                let covers_target = intersection.is_some_and(|rect| {
                    rect.x == 0 && rect.y == 0 && rect.width == full.width && rect.height == full.height
                });
                if !covers_target {
                    conn.render_fill_rectangles(render::PictOp::SRC, b.target.picture,
                        render::Color { red: 0x1515, green: 0x2323, blue: 0x3030, alpha: 65535 }, &[full])?;
                }
                if let (Some(src), Some(v), Some(r)) = (&render.source, self.previous, intersection) {
                    // The source picture already carries the viewport's transform.
                    let sx = (origin.0 + i32::from(r.x) - i32::from(v.x)) as i16;
                    let sy = (origin.1 + i32::from(r.y) - i32::from(v.y)) as i16;
                    conn.render_composite(render::PictOp::SRC, src.picture, 0u32, b.target.picture,
                        sx, sy, 0, 0, r.x, r.y, r.width, r.height)?;
                }
                conn.render_composite(render::PictOp::OVER, b.mask.picture, 0u32, b.target.picture,
                    0, 0, 0, 0, 0, 0, full.width, full.height)?;
                conn.copy_area(b.target.pixmap, overlay.window, self.gc, 0, 0, 0, 0, full.width, full.height)?;
            }
            Storage::Software { frame, strip } => {
                if let Some(c) = update { overlay.software = Some(c); }
                let Some(c) = &overlay.software else { return Ok(()); };
                let width = usize::from(c.pw);
                strip.resize(width * 32 * 4, 0);
                for first in (0..c.ph).step_by(32) {
                    let rows = (c.ph - first).min(32);
                    let len = usize::from(rows) * width * 4;
                    for row in 0..rows {
                        let y = origin.1 + i32::from(first + row);
                        for x in 0..width {
                            let screen_x = origin.0 + x as i32;
                            let mask_offset = (usize::from(first + row) * width + x) * 4;
                            let mask = &c.data[mask_offset..mask_offset + 4];
                            let under = match (&*frame, self.previous) {
                                (Some(f), Some(v)) if (0..i32::from(v.height)).contains(&(y - i32::from(v.y)))
                                    && (0..i32::from(v.width)).contains(&(screen_x - i32::from(v.x))) => {
                                    let sx = (v.source_x + (f64::from(screen_x - i32::from(v.x)) + 0.5) * v.dx) as usize;
                                    let sy = (v.source_y + (f64::from(y - i32::from(v.y)) + 0.5) * v.dy) as usize;
                                    let off = (sy.min(usize::from(f.height)-1) * usize::from(f.width)
                                        + sx.min(usize::from(f.width)-1)) * 4;
                                    &f.pixels[off..off+3]
                                }
                                _ => &[0x30, 0x23, 0x15][..],
                            };
                            let out = (usize::from(row) * width + x) * 4;
                            strip[out + 3] = 255;
                            for k in 0..3 {
                                strip[out+k] = mask[k] + (u16::from(under[k]) * u16::from(255-mask[3]) / 255) as u8;
                            }
                        }
                    }
                    put(conn, overlay.window, self.gc, self.depth, c.pw, rows, &strip[..len], 0, first as i16)?;
                }
            }
        }
        Ok(())
    }

    pub fn release(&mut self, conn: &RustConnection) {
        if let Storage::Server(render) = &mut self.storage {
            if let Some(src) = render.source.take() {
                src.release(conn);
            }
            let _ = conn.render_free_picture(render.destination);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fit_reports_physical_scale_against_rotated_anamorphic_presentation() {
        // Encoded 360×240, SAR 4:3, rotated 90° => 240×480 square-pixel reference.
        let encoded = (360, 240);
        let reference = (240, 480);
        let normal = display_geometry((480, 403), reference, None);
        assert_eq!(normal.dimensions(encoded, 480), "Source 360×240   ·   Display 202×403 px · Ref 240×480");
        assert_eq!(normal.zoom_label(false), "Fit 84%");
        let hidpi = display_geometry((960, 806), reference, None);
        assert_eq!(hidpi.zoom_label(false), "Fit 167.9%");
    }

    #[test]
    fn upgrades_only_when_native_detail_is_visible() {
        assert!(!needs_full_hd((500, 442), (1920, 1080), None));
        assert!(!needs_full_hd((500, 442), (1920, 1080), Some(0.7)));
        assert!(needs_full_hd((500, 442), (1920, 1080), Some(0.8)));
        assert!(needs_full_hd((1080, 1920), (1080, 1920), None));
        assert!(!needs_full_hd((1920, 1080), (320, 180), Some(2.0)));
    }
    #[test]
    fn zoom_samples_original_source_units_after_decode_downscaling() {
        let v = viewport((500, 442), (1920, 1080), (960, 540), Some(0.5));
        assert_eq!((v.width, v.height), (500, 442));
        assert_eq!((v.dx, v.dy), (1.0, 1.0));
        assert_eq!((v.source_x, v.source_y), (230.0, 49.0));
    }
    #[test]
    fn extreme_zoom_and_fit_keep_all_output_in_the_viewport() {
        let fit = viewport((500, 442), (320, 180), (320, 180), None);
        assert_eq!((fit.x, fit.y, fit.width, fit.height), (0, 80, 500, 281));
        let high = viewport((500, 442), (8000, 4500), (1280, 720), Some(40.0));
        assert_eq!((high.x, high.y, high.width, high.height), (0, 0, 500, 442));
        assert!(high.source_x > 630.0 && high.source_x < 640.0);
    }
}
