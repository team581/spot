//! JPEG to grayscale. CPU decoding lets cameras decode in parallel without waiting
//! on the shared NVJPG engine.

use zune_core::bytestream::ZCursor;
use zune_core::colorspace::ColorSpace;
use zune_core::options::DecoderOptions;
use zune_jpeg::JpegDecoder;

pub fn dimensions(jpeg: &[u8]) -> anyhow::Result<(u32, u32)> {
    Jpeg::new(jpeg).map(|jpeg| jpeg.size())
}

/// A JPEG with its header parsed once, for its size and then its grayscale.
pub struct Jpeg<'a> {
    decoder: JpegDecoder<ZCursor<&'a [u8]>>,
    size: (u32, u32),
}

impl<'a> Jpeg<'a> {
    pub fn new(jpeg: &'a [u8]) -> anyhow::Result<Self> {
        let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::Luma);
        let mut decoder = JpegDecoder::new_with_options(ZCursor::new(jpeg), options);
        decoder.decode_headers()?;
        let info = decoder.info().ok_or_else(|| anyhow::anyhow!("missing JPEG header"))?;
        Ok(Self { decoder, size: (info.width.into(), info.height.into()) })
    }

    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// Decodes grayscale into `out`, which must be exactly one frame.
    pub fn decode_into(mut self, out: &mut [u8]) -> anyhow::Result<()> {
        let size = self
            .decoder
            .output_buffer_size()
            .ok_or_else(|| anyhow::anyhow!("JPEG size overflows"))?;
        anyhow::ensure!(size == out.len(), "JPEG is {size} bytes of gray, expected {}", out.len());
        self.decoder.decode_into(out)?;
        Ok(())
    }
}
