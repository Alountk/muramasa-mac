//! The flat pictures the launcher and the player's menus are made of, drawn on the CPU: a canvas of RGBA pixels,
//! drawings laid over it, and text. What is drawn, and where, is up to the caller.
use ab_glyph::{Font, FontVec, Glyph, PxScale, ScaleFont};

/// A drawing: lines on a transparent ground.
pub struct Art {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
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
                if px < 0 || py < 0 || px >= self.width as i32 || py >= self.height as i32 {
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

/// `text`, or its end behind an ellipsis when it is wider than `width` at `size`.
pub fn fit(font: &FontVec, size: f32, width: f32, text: &str) -> String {
    let scaled = font.as_scaled(PxScale::from(size));
    let wide = |t: &str| {
        t.chars()
            .map(|c| scaled.h_advance(scaled.glyph_id(c)))
            .sum::<f32>()
    };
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
}
