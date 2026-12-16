//! The flat pictures the launcher and the player's menus are made of, drawn on the CPU: a canvas of RGBA pixels,
//! drawings laid over it, and text. What is drawn, and where, is up to the caller.
use ab_glyph::{Font, FontVec, Glyph, PxScale, ScaleFont};

/// A drawing: lines on a transparent ground.
pub struct Art {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

impl Art {
    /// The pixels of a PNG file of 8-bit RGBA. `None` for any other file, PNGs of other formats included.
    pub fn from_png(file: &[u8]) -> Option<Art> {
        let mut reader = png::Decoder::new(std::io::Cursor::new(file))
            .read_info()
            .ok()?;
        if reader.output_color_type() != (png::ColorType::Rgba, png::BitDepth::Eight) {
            return None;
        }
        let mut rgba = vec![0; reader.output_buffer_size()?];
        let frame = reader.next_frame(&mut rgba).ok()?;
        Some(Art {
            width: frame.width as usize,
            height: frame.height as usize,
            rgba,
        })
    }
}

impl Art {
    /// The drawing at `width` pixels across, keeping its proportions; each new pixel is the average of the ones it covers.
    pub fn resized(&self, width: usize) -> Art {
        let width = width.max(1);
        let height = (self.height * width / self.width.max(1)).max(1);
        let mut rgba = Vec::with_capacity(width * height * 4);
        for y in 0..height {
            let (y0, y1) = (
                y * self.height / height,
                ((y + 1) * self.height / height).max(y * self.height / height + 1),
            );
            for x in 0..width {
                let (x0, x1) = (
                    x * self.width / width,
                    ((x + 1) * self.width / width).max(x * self.width / width + 1),
                );
                let mut sum = [0u32; 4];
                for sy in y0..y1.min(self.height) {
                    for sx in x0..x1.min(self.width) {
                        let at = (sy * self.width + sx) * 4;
                        for (total, v) in sum.iter_mut().zip(&self.rgba[at..at + 4]) {
                            *total += u32::from(*v);
                        }
                    }
                }
                let n = ((y1.min(self.height) - y0) * (x1.min(self.width) - x0)).max(1) as u32;
                rgba.extend(sum.iter().map(|t| (t / n) as u8));
            }
        }
        Art {
            width,
            height,
            rgba,
        }
    }
}

/// A picture drawn into memory, `width` by `height` pixels of RGBA.
pub struct Canvas {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

impl Canvas {
    /// A canvas of one colour.
    pub fn new(width: usize, height: usize, colour: [u8; 4]) -> Canvas {
        Canvas {
            width,
            height,
            rgba: colour.repeat(width * height),
        }
    }

    pub fn fill(&mut self, x: usize, y: usize, width: usize, height: usize, colour: [u8; 4]) {
        for row in y..(y + height).min(self.height) {
            for column in x..(x + width).min(self.width) {
                let at = (row * self.width + column) * 4;
                self.rgba[at..at + 4].copy_from_slice(&colour);
            }
        }
    }

    /// Mixes the rectangle towards white, so that only `amount` (0 to 1) of what is there shows.
    pub fn fade(&mut self, x: usize, y: usize, width: usize, height: usize, amount: f32) {
        for row in y..(y + height).min(self.height) {
            for column in x..(x + width).min(self.width) {
                let at = (row * self.width + column) * 4;
                for byte in &mut self.rgba[at..at + 3] {
                    *byte = (255.0 - (255.0 - f32::from(*byte)) * amount).round() as u8;
                }
            }
        }
    }

    /// Lays a drawing over what is there, with its top left corner at `(x, y)`.
    pub fn lay(&mut self, art: &Art, x: usize, y: usize) {
        for row in 0..art.height.min(self.height.saturating_sub(y)) {
            for column in 0..art.width.min(self.width.saturating_sub(x)) {
                let from = &art.rgba[(row * art.width + column) * 4..][..4];
                let at = ((y + row) * self.width + x + column) * 4;
                let cover = f32::from(from[3]) / 255.0;
                for (under, over) in self.rgba[at..at + 3].iter_mut().zip(from) {
                    let mixed = f32::from(*under) * (1.0 - cover) + f32::from(*over) * cover;
                    *under = mixed as u8;
                }
            }
        }
    }

    /// Fills the ellipse with centre `(x, y)`.
    pub fn ellipse(
        &mut self,
        x: usize,
        y: usize,
        half_width: usize,
        half_height: usize,
        colour: [u8; 4],
    ) {
        let (w, h) = (half_width as f32, half_height as f32);
        for row in y.saturating_sub(half_height)..=y + half_height {
            let dy = (row as f32 - y as f32) / h;
            let reach = (w * (1.0 - dy * dy).max(0.0).sqrt()) as usize;
            self.fill(x.saturating_sub(reach), row, 2 * reach + 1, 1, colour);
        }
    }

    /// Writes `text` with its baseline at `y`, starting at `x`, over what is there (which must be near opaque).
    pub fn write(
        &mut self,
        font: &FontVec,
        size: f32,
        x: f32,
        y: f32,
        colour: [u8; 4],
        text: &str,
    ) {
        self.write_within(font, size, x, y, colour, text, (0.0, self.width as f32));
    }

    /// Like [`Canvas::write`], but only the pixels between the columns `within` (left, right) are drawn.
    #[allow(clippy::too_many_arguments)]
    pub fn write_within(
        &mut self,
        font: &FontVec,
        size: f32,
        x: f32,
        y: f32,
        colour: [u8; 4],
        text: &str,
        within: (f32, f32),
    ) {
        let scaled = font.as_scaled(PxScale::from(size));
        let mut pen = x;
        for c in text.chars() {
            let id = scaled.glyph_id(c);
            let glyph: Glyph = id.with_scale_and_position(size, ab_glyph::point(pen, y));
            pen += scaled.h_advance(id);
            let Some(outline) = font.outline_glyph(glyph) else {
                continue;
            };
            let bounds = outline.px_bounds();
            outline.draw(|dx, dy, cover| {
                let (px, py) = (
                    bounds.min.x as i32 + dx as i32,
                    bounds.min.y as i32 + dy as i32,
                );
                if px < 0
                    || py < 0
                    || px >= self.width as i32
                    || py >= self.height as i32
                    || (px as f32) < within.0
                    || px as f32 >= within.1
                {
                    return;
                }
                let at = (py as usize * self.width + px as usize) * 4;
                let cover = cover.clamp(0.0, 1.0);
                for (under, over) in self.rgba[at..at + 3].iter_mut().zip(colour) {
                    let mixed = f32::from(*under) * (1.0 - cover) + f32::from(over) * cover;
                    *under = mixed.round() as u8;
                }
            });
        }
    }
}

/// How far a line of text that is `overflow` pixels wider than its room is moved left, `ms` milliseconds into its
/// marquee: it waits showing its start, runs to its end at a steady pace, waits there, and runs back. Zero when it fits.
pub fn marquee_offset(overflow: f32, ms: u64) -> f32 {
    const WAIT: f32 = 1200.0;
    const SPEED: f32 = 0.045; // pixels per millisecond
    if overflow <= 0.0 {
        return 0.0;
    }
    let run = overflow / SPEED;
    let t = ms as f32 % (2.0 * (WAIT + run));
    if t < WAIT {
        0.0
    } else if t < WAIT + run {
        (t - WAIT) * SPEED
    } else if t < 2.0 * WAIT + run {
        overflow
    } else {
        overflow - (t - 2.0 * WAIT - run) * SPEED
    }
}

/// How wide `text` is at `size`.
pub fn width(font: &FontVec, size: f32, text: &str) -> f32 {
    let scaled = font.as_scaled(PxScale::from(size));
    text.chars()
        .map(|c| scaled.h_advance(scaled.glyph_id(c)))
        .sum()
}

/// `text`, or its end behind an ellipsis when it is wider than `width` at `size`.
pub fn fit(font: &FontVec, size: f32, width: f32, text: &str) -> String {
    let wide = |t: &str| self::width(font, size, t);
    if wide(text) <= width {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    (1..chars.len())
        .map(|cut| format!("…{}", chars[cut..].iter().collect::<String>()))
        .find(|t| wide(t) <= width)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rectangle_is_filled_and_clipped_to_the_canvas() {
        let mut canvas = Canvas::new(4, 3, [0, 0, 0, 255]);
        canvas.fill(2, 1, 10, 10, [9, 8, 7, 255]);
        let at = |x: usize, y: usize| canvas.rgba[(y * 4 + x) * 4..][..4].to_vec();
        assert_eq!(at(3, 2), [9, 8, 7, 255]);
        assert_eq!(at(1, 1), [0, 0, 0, 255], "outside the rectangle");
        assert_eq!(canvas.rgba.len(), 4 * 3 * 4, "nothing grew");
    }

    #[test]
    fn a_drawing_covers_what_is_under_it_by_its_opacity() {
        let mut canvas = Canvas::new(2, 1, [100, 100, 100, 255]);
        let art = Art {
            width: 2,
            height: 1,
            rgba: vec![200, 200, 200, 255, 200, 200, 200, 0],
        };
        canvas.lay(&art, 0, 0);
        assert_eq!(canvas.rgba[0..3], [200, 200, 200], "opaque");
        assert_eq!(canvas.rgba[4..7], [100, 100, 100], "transparent");
    }

    #[test]
    fn a_drawing_partly_off_the_canvas_is_cut() {
        let mut canvas = Canvas::new(2, 2, [0, 0, 0, 255]);
        let art = Art {
            width: 3,
            height: 3,
            rgba: vec![255; 3 * 3 * 4],
        };
        canvas.lay(&art, 1, 1);
        assert_eq!(canvas.rgba.len(), 2 * 2 * 4);
        assert_eq!(canvas.rgba[12..15], [255, 255, 255]);
    }

    #[test]
    fn fading_mixes_towards_white() {
        let mut canvas = Canvas::new(1, 1, [0, 0, 0, 255]);
        canvas.fade(0, 0, 1, 1, 0.5);
        assert_eq!(canvas.rgba[0..3], [128, 128, 128]);
    }

    #[test]
    fn a_drawing_is_resized_keeping_its_proportions_and_averaging_what_it_covers() {
        let art = Art {
            width: 4,
            height: 2,
            rgba: [[0, 0, 0, 255], [100, 100, 100, 255]]
                .iter()
                .cycle()
                .take(8)
                .flatten()
                .copied()
                .collect(),
        };
        let small = art.resized(2);
        assert_eq!((small.width, small.height), (2, 1));
        assert_eq!(small.rgba[..4], [50, 50, 50, 255]);
    }

    #[test]
    fn a_png_is_read_as_rgba_and_other_bytes_are_refused() {
        assert!(Art::from_png(b"not a picture").is_none());
    }

    #[test]
    fn a_png_that_is_not_eight_bit_rgba_is_refused_rather_than_misread() {
        let mut file = Vec::new();
        let mut out = png::Encoder::new(&mut file, 1, 1);
        out.set_color(png::ColorType::Rgb);
        out.set_depth(png::BitDepth::Eight);
        out.write_header()
            .unwrap()
            .write_image_data(&[1, 2, 3])
            .unwrap();
        assert!(Art::from_png(&file).is_none());

        let mut file = Vec::new();
        let mut out = png::Encoder::new(&mut file, 1, 1);
        out.set_color(png::ColorType::Rgba);
        out.set_depth(png::BitDepth::Eight);
        out.write_header()
            .unwrap()
            .write_image_data(&[1, 2, 3, 4])
            .unwrap();
        assert_eq!(Art::from_png(&file).map(|a| a.rgba), Some(vec![1, 2, 3, 4]));
    }

    #[test]
    fn a_marquee_waits_runs_to_the_end_waits_and_comes_back() {
        assert_eq!(marquee_offset(0.0, 5000), 0.0, "fits: still");
        let overflow = 90.0; // two seconds of running
        assert_eq!(marquee_offset(overflow, 0), 0.0);
        assert_eq!(marquee_offset(overflow, 1100), 0.0, "waits at the start");
        let half = marquee_offset(overflow, 1200 + 1000);
        assert!((half - 45.0).abs() < 0.5, "{half}");
        assert_eq!(
            marquee_offset(overflow, 1200 + 2000 + 600),
            overflow,
            "waits at the end"
        );
        let back = marquee_offset(overflow, 1200 + 2000 + 1200 + 1000);
        assert!((back - 45.0).abs() < 0.5, "{back}");
        assert_eq!(
            marquee_offset(overflow, 2 * (1200 + 2000)),
            0.0,
            "and again"
        );
    }

    #[test]
    fn text_written_within_columns_leaves_the_rest_untouched() {
        let Some(font) =
            std::fs::read("/System/Library/Fonts/Supplemental/Times New Roman Bold.ttf")
                .ok()
                .and_then(|b| FontVec::try_from_vec(b).ok())
        else {
            return;
        };
        let mut canvas = Canvas::new(200, 40, [255, 255, 255, 255]);
        canvas.write_within(
            &font,
            24.0,
            0.0,
            30.0,
            [0, 0, 0, 255],
            "MMMMMMMMMM",
            (50.0, 100.0),
        );
        let inked = |x0: usize, x1: usize| {
            (0..40).any(|y| (x0..x1).any(|x| canvas.rgba[(y * 200 + x) * 4] < 200))
        };
        assert!(inked(50, 100));
        assert!(!inked(0, 50) && !inked(100, 200));
    }
}
