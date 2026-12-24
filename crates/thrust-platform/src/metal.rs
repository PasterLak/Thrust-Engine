#![allow(unsafe_code)]

use crate::Window;
use objc2::rc::Retained;
use objc2_app_kit::NSView;
use objc2_core_foundation::CGSize;
use objc2_core_graphics::{CGColorSpace, kCGColorSpaceSRGB};
use objc2_quartz_core::CAMetalLayer;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use thrust_core::{Error, Result};

pub struct MetalSurface {
    layer: Retained<CAMetalLayer>,
    window: Window,
}

impl MetalSurface {
    pub fn for_window(window: &Window) -> Result<Self> {
        let handle = window
            .window_handle()
            .map_err(Error::wrap("metal.surface", "window handle"))?;
        let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
            return Err(Error::new("metal.surface", "the window is not an AppKit window"));
        };
        let view = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
        let layer = CAMetalLayer::new();
        let colors = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }));
        layer.setColorspace(colors.as_deref());
        view.setLayer(Some(&layer));
        view.setWantsLayer(true);
        let surface = Self {
            layer,
            window: window.clone(),
        };
        surface.fit(window.size());
        Ok(surface)
    }

    pub fn layer(&self) -> &CAMetalLayer {
        &self.layer
    }

    pub fn fit(&self, size: [u32; 2]) {
        let [width, height] = size.map(|side| f64::from(side.max(1)));
        self.layer.setContentsScale(self.window.scale());
        self.layer.setDrawableSize(CGSize { width, height });
    }
}
