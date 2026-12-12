//! A borrowed 8-bit grayscale image.

use super::geometry::Vec2;

#[derive(Clone, Copy)]
pub struct ImageView<'a> {
    data: &'a [u8],
    width: usize,
    height: usize,
    /// Bytes between rows.
    stride: usize,
}

impl<'a> ImageView<'a> {
    pub fn new(data: &'a [u8], width: usize, height: usize, stride: usize) -> Option<Self> {
        if width == 0 || height == 0 || stride < width {
            return None;
        }
        let needed = (height - 1).checked_mul(stride)?.checked_add(width)?;
        (data.len() >= needed).then_some(Self { data, width, height, stride })
    }

    #[cfg_attr(not(feature = "jetson"), allow(dead_code))]
    pub fn data(&self) -> &'a [u8] {
        self.data
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn height(&self) -> usize {
        self.height
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn stride(&self) -> usize {
        self.stride
    }

    pub fn row(&self, y: usize) -> &'a [u8] {
        assert!(y < self.height, "row {y} out of bounds for height {}", self.height);
        &self.data[y * self.stride..y * self.stride + self.width]
    }

    /// Bilinear sample with pixel centres at integer coordinates, or `None` outside the image.
    #[inline]
    pub fn bilinear(&self, p: Vec2) -> Option<f32> {
        let (x, y) = (p.x, p.y);
        if !(x >= 0.0 && y >= 0.0 && x < (self.width - 1) as f32 && y < (self.height - 1) as f32) {
            return None;
        }
        let (x0, y0) = (x as usize, y as usize);
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let i = y0 * self.stride + x0;
        // SAFETY: x0 + 1 < width and y0 + 1 < height were checked above, and the constructor
        // checked that the data covers every row.
        let (a, b, c, d) = unsafe {
            (
                *self.data.get_unchecked(i) as f32,
                *self.data.get_unchecked(i + 1) as f32,
                *self.data.get_unchecked(i + self.stride) as f32,
                *self.data.get_unchecked(i + self.stride + 1) as f32,
            )
        };
        let top = a + (b - a) * fx;
        let bottom = c + (d - c) * fx;
        Some(top + (bottom - top) * fy)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_empty_dimensions_and_stride_overflow() {
        assert!(ImageView::new(&[], 0, 0, 0).is_none());
        assert!(ImageView::new(&[0; 10], 0, 4, 4).is_none());
        assert!(ImageView::new(&[0; 10], 4, 0, 4).is_none());
        assert!(ImageView::new(&[0; 10], 4, 2, 3).is_none());
        assert!(ImageView::new(&[0; 10], 4, usize::MAX, usize::MAX).is_none());
    }

    #[test]
    fn bilinear_handles_unit_and_boundary_coordinates() {
        let one = ImageView::new(&[42], 1, 1, 1).unwrap();
        assert_eq!(one.bilinear(Vec2::new(0.0, 0.0)), None);

        let img = ImageView::new(&[10, 20, 99, 30, 40, 99], 2, 2, 3).unwrap();
        assert_eq!(img.width(), 2);
        assert_eq!(img.height(), 2);
        assert_eq!(img.stride(), 3);
        assert_eq!(img.data().len(), 6);
        assert_eq!(img.bilinear(Vec2::new(0.5, 0.5)), Some(25.0));
        assert_eq!(img.bilinear(Vec2::new(1.0, 0.0)), None);
        assert_eq!(img.bilinear(Vec2::new(0.0, 1.0)), None);
    }
}
