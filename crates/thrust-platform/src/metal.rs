#![allow(unsafe_code)]

use crate::Window;
use objc2::rc::Retained;
#[cfg(target_os = "macos")]
use objc2_app_kit::NSView;
use objc2_core_foundation::CGSize;
use objc2_core_graphics::{CGColorSpace, kCGColorSpaceSRGB};
use objc2_quartz_core::CAMetalLayer;
#[cfg(target_os = "ios")]
use objc2_quartz_core::CATransaction;
#[cfg(target_os = "ios")]
use objc2_ui_kit::UIView;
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
        let layer = CAMetalLayer::new();
        let colors = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }));
        layer.setColorspace(colors.as_deref());
        attach(handle.as_raw(), &layer)?;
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
        #[cfg(target_os = "ios")]
        if let Some(below) = self.layer.superlayer()
            && below.bounds() != self.layer.frame()
        {
            CATransaction::begin();
            CATransaction::setDisableActions(true);
            self.layer.setFrame(below.bounds());
            CATransaction::commit();
        }
    }
}

#[cfg(target_os = "macos")]
fn attach(handle: RawWindowHandle, layer: &CAMetalLayer) -> Result<()> {
    let RawWindowHandle::AppKit(handle) = handle else {
        return Err(Error::new("metal.surface", "the window is not an AppKit window"));
    };
    let view = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
    view.setLayer(Some(layer));
    view.setWantsLayer(true);
    Ok(())
}

#[cfg(target_os = "ios")]
fn attach(handle: RawWindowHandle, layer: &CAMetalLayer) -> Result<()> {
    let RawWindowHandle::UiKit(handle) = handle else {
        return Err(Error::new("metal.surface", "the window is not a UIKit window"));
    };
    let view = unsafe { handle.ui_view.cast::<UIView>().as_ref() };
    view.layer().addSublayer(layer);
    Ok(())
}
