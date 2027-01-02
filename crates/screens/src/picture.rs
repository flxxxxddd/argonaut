//! Pictures of a screen: how two of them differ, and where.
use std::io::Cursor;

use image::{DynamicImage, ImageFormat, Rgba, RgbaImage, imageops::FilterType};

use crate::Area;

#[derive(Clone, Debug)]
pub struct Picture {
    pub kind: &'static str,
    pub data: Vec<u8>,
    /// how large it is in points
    pub w: f64,
    pub h: f64,
}
/// The sides of the squares that are compared, in points.
const CELL: u32 = 8;

pub struct Differs {
    /// how much of it is not the same, from 0 to 1
    pub part: f64,
    /// where, the largest first
    pub areas: Vec<Area>,
    /// the screen with a frame around each of these places
    pub shown: Picture,
}
impl Picture {
    pub fn read(data: &[u8]) -> Result<DynamicImage, String> {
        let mut reader = image::ImageReader::new(Cursor::new(data));
        reader.limits({
            let mut l = image::Limits::default();
            (l.max_image_width, l.max_image_height) = (Some(20_000), Some(20_000));
            l.max_alloc = Some(512 << 20);
            l
        });
        let reader = reader.with_guessed_format().map_err(|e| e.to_string())?;
        reader
            .decode()
            .map_err(|_| "only png and jpeg pictures can be read here".into())
    }
    pub fn of(image: &DynamicImage, w: f64, h: f64) -> Result<Self, String> {
        let mut data = vec![];
        let to = &mut Cursor::new(&mut data);
        let rgb = DynamicImage::ImageRgb8(image.to_rgb8());
        rgb.write_to(to, ImageFormat::Jpeg)
            .map_err(|e| e.to_string())?;
        Ok(Self {
            kind: "image/jpeg",
            data,
            w,
            h,
        })
    }
    /// How many dots it has, without reading all of it.
    pub fn size(data: &[u8]) -> Option<(u32, u32)> {
        let r = image::ImageReader::new(Cursor::new(data));
        r.with_guessed_format().ok()?.into_dimensions().ok()
    }
    /// The same picture has the same number.
    pub fn print(&self) -> u64 {
        use std::hash::{DefaultHasher, Hasher};
        let mut h = DefaultHasher::new();
        h.write(&self.data);
        h.finish()
    }
    /// A piece of it, or all of it, with so many dots for a point.
    pub fn cut(&self, dots: f64, part: Option<Area>) -> Result<Self, String> {
        let image = Self::read(&self.data)?;
        let now = image.width() as f64 / self.w.max(1.);
        let a = part.unwrap_or(Area {
            x: 0.,
            y: 0.,
            w: self.w,
            h: self.h,
        });
        let (x, y) = (a.x.clamp(0., self.w), a.y.clamp(0., self.h));
        let (w, h) = ((a.x + a.w).min(self.w) - x, (a.y + a.h).min(self.h) - y);
        if w < 1. || h < 1. {
            return Err("there is nothing to see of it".into());
        }
        let n = |v: f64| (v * now).round() as u32;
        let image = image.crop_imm(n(x), n(y), n(w).max(1), n(h).max(1));
        let to = (dots.min(now) / now).clamp(0.05, 1.);
        let size = |n: u32| ((n as f64 * to).round() as u32).max(1);
        let (wide, high) = (size(image.width()), size(image.height()));
        let image = match to < 0.99 {
            true => image.resize_exact(wide, high, FilterType::Triangle),
            false => image,
        };
        Self::of(&image, w, h)
    }
    /// How a screen differs from a design. The design may have more dots, or be longer: it is laid over from the top.
    pub fn against(&self, design: &[u8]) -> Result<Differs, String> {
        let screen = Self::read(&self.data)?;
        let design = Self::read(design)?;
        // both with one dot for a point
        let (w, h) = (
            (self.w.round() as u32).max(1),
            (self.h.round() as u32).max(1),
        );
        let here = screen.resize_exact(w, h, FilterType::Triangle).to_rgba8();
        let high = (design.height() as f64 * w as f64 / design.width() as f64).round() as u32;
        let there = design
            .resize_exact(w, high.max(1), FilterType::Triangle)
            .to_rgba8();
        let (part, cells, wide) = cells(&here, &there);
        let areas = areas(&cells, wide);
        let mut shown = here;
        for a in &areas {
            frame(&mut shown, a)
        }
        Ok(Differs {
            part,
            areas,
            shown: Self::of(&DynamicImage::ImageRgba8(shown), self.w, self.h)?,
        })
    }
}
/// Which squares are not alike. Letters are never drawn twice the same, so a square is taken as a whole.
fn cells(a: &RgbaImage, b: &RgbaImage) -> (f64, Vec<bool>, usize) {
    let (w, h) = (a.width(), a.height().min(b.height()).max(1));
    let (wide, high) = (w.div_ceil(CELL), h.div_ceil(CELL));
    let mut out = Vec::with_capacity((wide * high) as usize);
    for cy in 0..high {
        for cx in 0..wide {
            let (mut sum, mut mean, mut n) = (0f64, [0f64; 3], 0f64);
            for y in cy * CELL..((cy + 1) * CELL).min(h) {
                for x in cx * CELL..((cx + 1) * CELL).min(w) {
                    let (p, q) = (a.get_pixel(x, y).0, b.get_pixel(x, y.min(b.height() - 1)).0);
                    let mut far = 0f64;
                    for i in 0..3 {
                        let d = p[i] as f64 - q[i] as f64;
                        mean[i] += d;
                        far += d.abs()
                    }
                    sum += far / 3.;
                    n += 1.
                }
            }
            let tone = mean.iter().map(|m| (m / n).abs()).fold(0., f64::max);
            out.push(tone > 9. || sum / n > 26.)
        }
    }
    let part = out.iter().filter(|c| **c).count() as f64 / out.len().max(1) as f64;
    (part, out, wide as usize)
}
/// Squares that touch each other are one place.
fn areas(cells: &[bool], wide: usize) -> Vec<Area> {
    let high = cells.len() / wide.max(1);
    let mut seen = vec![false; cells.len()];
    let mut out: Vec<(usize, Area)> = vec![];
    for start in 0..cells.len() {
        if !cells[start] || seen[start] {
            continue;
        }
        let (mut left, mut top, mut right, mut low, mut n) = (wide, high, 0, 0, 0);
        let mut todo = vec![start];
        seen[start] = true;
        while let Some(i) = todo.pop() {
            let (x, y) = (i % wide, i / wide);
            (left, right) = (left.min(x), right.max(x));
            (top, low) = (top.min(y), low.max(y));
            n += 1;
            // over a gap of one square as well
            for ny in y.saturating_sub(2)..(y + 3).min(high) {
                for nx in x.saturating_sub(2)..(x + 3).min(wide) {
                    let j = ny * wide + nx;
                    if cells[j] && !seen[j] {
                        seen[j] = true;
                        todo.push(j)
                    }
                }
            }
        }
        let c = CELL as f64;
        let area = Area {
            x: left as f64 * c,
            y: top as f64 * c,
            w: (right - left + 1) as f64 * c,
            h: (low - top + 1) as f64 * c,
        };
        out.push((n, area))
    }
    out.sort_by_key(|a| std::cmp::Reverse(a.0));
    // a square alone is a letter that was drawn a little differently
    out.retain(|a| a.0 > 1);
    out.truncate(24);
    out.into_iter().map(|a| a.1).collect()
}
fn frame(on: &mut RgbaImage, a: &Area) {
    let (w, h) = on.dimensions();
    let ink = Rgba([235, 40, 70, 255]);
    let (x0, y0) = (
        (a.x as u32).saturating_sub(2),
        (a.y as u32).saturating_sub(2),
    );
    let (x1, y1) = (
        ((a.x + a.w) as u32 + 1).min(w - 1),
        ((a.y + a.h) as u32 + 1).min(h - 1),
    );
    for t in 0..2 {
        for x in x0..=x1 {
            on.put_pixel(x, (y0 + t).min(h - 1), ink);
            on.put_pixel(x, y1.saturating_sub(t), ink)
        }
        for y in y0..=y1 {
            on.put_pixel((x0 + t).min(w - 1), y, ink);
            on.put_pixel(x1.saturating_sub(t), y, ink)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sheet(w: u32, h: u32, box_at: Option<(u32, u32)>) -> Picture {
        let mut i = RgbaImage::from_pixel(w, h, Rgba([250, 250, 250, 255]));
        if let Some((x, y)) = box_at {
            for dy in 0..40 {
                for dx in 0..80 {
                    i.put_pixel(x + dx, y + dy, Rgba([40, 90, 200, 255]))
                }
            }
        }
        Picture::of(&DynamicImage::ImageRgba8(i), w as f64, h as f64).unwrap()
    }
    #[test]
    fn finds_where_it_differs() {
        let a = sheet(400, 300, Some((80, 80)));
        let same = a.against(&a.data).unwrap();
        assert_eq!((same.part, same.areas.len()), (0., 0));
        let moved = a.against(&sheet(400, 300, Some((240, 200))).data).unwrap();
        assert_eq!(moved.areas.len(), 2, "{:?}", moved.areas);
        let first = moved.areas[0];
        assert!(first.w >= 80. && first.w <= 100., "{first:?}");
        assert!(moved.part > 0.02 && moved.part < 0.12);
        // twice as many dots, and the same
        let big = Picture::read(&a.data).unwrap();
        let big = big.resize_exact(800, 600, FilterType::Triangle);
        let big = Picture::of(&big, 400., 300.).unwrap();
        assert!(a.against(&big.data).unwrap().part < 0.02);
        assert!(a.against(b"nothing").is_err());
    }
}
