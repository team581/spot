use std::ffi::{c_int, c_void};
use std::ptr::NonNull;

unsafe extern "C" {
    fn spot_encoder(width: c_int, height: c_int) -> *mut c_void;
    fn spot_encode(
        encoder: *mut c_void,
        gray: *const u8,
        neutral: *const u8,
        width: c_int,
        pts: i64,
        force_idr: c_int,
        data: *mut *const u8,
        key: *mut c_int,
    ) -> c_int;
    fn x264_encoder_close(encoder: *mut c_void);
}

pub struct Encoder {
    handle: NonNull<c_void>,
    pub size: (u32, u32),
    neutral: Vec<u8>,
    pts: i64,
    last_key: Option<i64>,
}

impl Encoder {
    pub fn new(size: (u32, u32)) -> anyhow::Result<Self> {
        let (w, h) = size;
        anyhow::ensure!(
            w.is_multiple_of(2) && h.is_multiple_of(2),
            "H.264 requires even dimensions"
        );
        // SAFETY: x264 validates the dimensions and returns an owned encoder or null.
        let handle = NonNull::new(unsafe { spot_encoder(w.try_into()?, h.try_into()?) })
            .ok_or_else(|| anyhow::anyhow!("could not open x264"))?;
        Ok(Self {
            handle,
            size,
            neutral: vec![128; w as usize * h as usize / 4],
            pts: 0,
            last_key: None,
        })
    }

    pub fn encode(
        &mut self,
        gray: &[u8],
        capture: i64,
        new_segment: bool,
    ) -> anyhow::Result<(&[u8], bool)> {
        anyhow::ensure!(gray.len() == self.neutral.len() * 4, "wrong grayscale frame size");
        let force = new_segment || self.last_key.is_none_or(|last| capture - last >= 1_000_000);
        let mut data = std::ptr::null();
        let mut key = 0;
        // SAFETY: both planes match the configured size. x264 reads them during this call.
        let len = unsafe {
            spot_encode(
                self.handle.as_ptr(),
                gray.as_ptr(),
                self.neutral.as_ptr(),
                self.size.0 as c_int,
                self.pts,
                force.into(),
                &mut data,
                &mut key,
            )
        };
        anyhow::ensure!(len > 0, "x264 returned no frame");
        self.pts += 1;
        if key != 0 {
            self.last_key = Some(capture);
        }
        // SAFETY: the NALs form one contiguous buffer valid until the next mutable call.
        Ok((unsafe { std::slice::from_raw_parts(data, len as usize) }, key != 0))
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        // SAFETY: this encoder owns the handle exclusively.
        unsafe { x264_encoder_close(self.handle.as_ptr()) }
    }
}
