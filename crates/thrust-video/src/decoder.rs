use rav1d::include::dav1d::data::Dav1dData;
use rav1d::include::dav1d::dav1d::{Dav1dContext, Dav1dSettings};
use rav1d::include::dav1d::headers::{DAV1D_PIXEL_LAYOUT_I400, DAV1D_PIXEL_LAYOUT_I420};
use rav1d::include::dav1d::picture::Dav1dPicture;
use rav1d::src::lib::{
    dav1d_close, dav1d_data_create, dav1d_data_unref, dav1d_default_settings, dav1d_flush, dav1d_get_picture,
    dav1d_open, dav1d_picture_unref, dav1d_send_data,
};
use std::mem::MaybeUninit;
use std::ptr::NonNull;
use thrust_core::{Error, Result};

const AGAIN: i32 = if cfg!(target_vendor = "apple") { -35 } else { -11 };
const WIDE: u32 = 1;
const UNKNOWN: u32 = 2;

pub struct Decoder {
    context: Option<Dav1dContext>,
}

pub struct Planes<'a> {
    pub size: [usize; 2],
    pub time: i64,
    pub wide: bool,
    pub full: bool,
    pub luma: (&'a [u8], usize),
    pub chroma: Option<([&'a [u8]; 2], usize)>,
}

fn broken(reason: &str) -> Error {
    Error::new("video.decode", reason.to_owned())
}

fn plane(picture: &Dav1dPicture, index: usize, rows: usize, width: usize) -> Result<(&[u8], usize)> {
    let stride = picture.stride[index.min(1)];
    let (Some(data), Ok(stride)) = (picture.data[index], usize::try_from(stride)) else {
        return Err(broken("a picture without pixels"));
    };
    let bytes = stride * (rows - 1) + width;
    let pixels = unsafe { std::slice::from_raw_parts(data.cast::<u8>().as_ptr(), bytes) };
    Ok((pixels, stride))
}

impl Decoder {
    pub fn new(threads: usize) -> Result<Self> {
        let mut settings = MaybeUninit::<Dav1dSettings>::uninit();
        let mut context = None;
        let opened = unsafe {
            dav1d_default_settings(NonNull::from(&mut settings).cast());
            let mut settings = settings.assume_init();
            settings.n_threads = threads as i32;
            settings.max_frame_delay = threads.min(4) as i32;
            dav1d_open(
                Some(NonNull::from(&mut context)),
                Some(NonNull::from(&mut settings)),
            )
        };
        if opened.0 != 0 || context.is_none() {
            return Err(broken("the decoder did not start"));
        }
        Ok(Self { context })
    }

    pub fn send(&mut self, packet: &[u8], time: i64) -> Result<bool> {
        let mut data = Dav1dData::default();
        let sent = unsafe {
            let target = dav1d_data_create(Some(NonNull::from(&mut data)), packet.len());
            if target.is_null() {
                return Err(broken("no memory for a packet"));
            }
            target.copy_from_nonoverlapping(packet.as_ptr(), packet.len());
            data.m.timestamp = time;
            let sent = dav1d_send_data(self.context, Some(NonNull::from(&mut data)));
            if sent.0 != 0 {
                dav1d_data_unref(Some(NonNull::from(&mut data)));
            }
            sent
        };
        match sent.0 {
            0 => Ok(true),
            AGAIN => Ok(false),
            _ => Err(broken("a damaged packet")),
        }
    }

    pub fn receive<R>(&mut self, show: impl FnOnce(&Planes<'_>) -> R) -> Result<Option<R>> {
        let mut picture = Dav1dPicture::default();
        let got = unsafe { dav1d_get_picture(self.context, Some(NonNull::from(&mut picture))) };
        match got.0 {
            0 => {}
            AGAIN => return Ok(None),
            _ => return Err(broken("a damaged picture")),
        }
        let shown = Self::planes(&picture).map(|planes| show(&planes));
        unsafe { dav1d_picture_unref(Some(NonNull::from(&mut picture))) };
        shown.map(Some)
    }

    fn planes(picture: &Dav1dPicture) -> Result<Planes<'_>> {
        let [width, height] = [picture.p.w, picture.p.h].map(|side| side.max(1) as usize);
        let colored = picture.p.layout == DAV1D_PIXEL_LAYOUT_I420;
        if picture.p.bpc != 8 || !(colored || picture.p.layout == DAV1D_PIXEL_LAYOUT_I400) {
            return Err(broken("only 8-bit 4:2:0 pictures are supported"));
        }
        let half = |index| plane(picture, index, height.div_ceil(2), width.div_ceil(2));
        let header = picture
            .seq_hdr
            .ok_or_else(|| broken("a picture without a header"))?;
        let (matrix, range) = unsafe { ((*header.as_ptr()).mtrx, (*header.as_ptr()).color_range) };
        Ok(Planes {
            wide: matrix == WIDE || (matrix == UNKNOWN && height >= 720),
            full: range != 0,
            size: [width, height],
            time: picture.m.timestamp,
            luma: plane(picture, 0, height, width)?,
            chroma: if colored {
                let (blue, stride) = half(1)?;
                Some(([blue, half(2)?.0], stride))
            } else {
                None
            },
        })
    }

    pub fn flush(&mut self) {
        if let Some(context) = self.context {
            unsafe { dav1d_flush(context) };
        }
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        unsafe { dav1d_close(Some(NonNull::from(&mut self.context))) };
    }
}
