use crate::metal::device::Gpu;
use crate::metal::recorder::Recorder;
use crate::metal::{RawDevice, RawTexture, failed, missing};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
#[cfg(target_os = "macos")]
use objc2_app_kit::NSView;
use objc2_core_foundation::CGSize;
use objc2_core_graphics::{CGColorSpace, kCGColorSpaceExtendedLinearSRGB, kCGColorSpaceSRGB};
use objc2_foundation::NSString;
use objc2_metal::{
    MTLCommandBuffer, MTLCommandEncoder, MTLDevice, MTLDrawable, MTLLibrary, MTLLoadAction, MTLPixelFormat,
    MTLPrimitiveType, MTLRenderCommandEncoder, MTLRenderPassDescriptor, MTLRenderPipelineDescriptor,
    MTLRenderPipelineState, MTLRenderStages, MTLStoreAction,
};
#[cfg(target_os = "ios")]
use objc2_quartz_core::CATransaction;
use objc2_quartz_core::{CAMetalDrawable, CAMetalLayer};
#[cfg(target_os = "ios")]
use objc2_ui_kit::UIView;
use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawWindowHandle};
use std::cell::Cell;
use thrust_core::{Error, Result};

const PLAIN: MTLPixelFormat = MTLPixelFormat::BGRA8Unorm;
const WIDE: MTLPixelFormat = MTLPixelFormat::RGBA16Float;
const SHADER: &str = include_str!("screen.metal");

pub trait SharedWindow: HasWindowHandle + HasDisplayHandle + Clone + Send + 'static {}

impl<W: HasWindowHandle + HasDisplayHandle + Clone + Send + 'static> SharedWindow for W {}

type State = Retained<ProtocolObject<dyn MTLRenderPipelineState>>;

pub(crate) struct Screen {
    layer: Retained<CAMetalLayer>,
    plain: State,
    wide: State,
    is_wide: Cell<bool>,
}

fn state(
    device: &RawDevice,
    library: &ProtocolObject<dyn MTLLibrary>,
    format: MTLPixelFormat,
) -> Result<State> {
    let info = MTLRenderPipelineDescriptor::new();
    let function = |name: &str| library.newFunctionWithName(&NSString::from_str(name));
    info.setVertexFunction(function("cover").as_deref());
    info.setFragmentFunction(function("show").as_deref());
    let color = unsafe { info.colorAttachments().objectAtIndexedSubscript(0) };
    color.setPixelFormat(format);
    device
        .newRenderPipelineStateWithDescriptor_error(&info)
        .map_err(failed("create the screen pipeline"))
}

#[cfg(target_os = "macos")]
fn attach(handle: RawWindowHandle, layer: &CAMetalLayer) -> Result<()> {
    let RawWindowHandle::AppKit(handle) = handle else {
        return Err(Error::new("gpu.window", "the window is not an AppKit window"));
    };
    let view = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
    view.setLayer(Some(layer));
    view.setWantsLayer(true);
    Ok(())
}

#[cfg(target_os = "ios")]
fn attach(handle: RawWindowHandle, layer: &CAMetalLayer) -> Result<()> {
    let RawWindowHandle::UiKit(handle) = handle else {
        return Err(Error::new("gpu.window", "the window is not a UIKit window"));
    };
    let view = unsafe { handle.ui_view.cast::<UIView>().as_ref() };
    let below = view.layer();
    layer.setFrame(below.bounds());
    below.addSublayer(layer);
    Ok(())
}

impl Screen {
    pub fn new<W: SharedWindow>(device: &RawDevice, window: &W) -> Result<Self> {
        let handle = window
            .window_handle()
            .map_err(Error::wrap("gpu.window", "window handle"))?;
        let library = device
            .newLibraryWithSource_options_error(&NSString::from_str(SHADER), None)
            .map_err(failed("compile the screen shader"))?;
        let layer = CAMetalLayer::new();
        layer.setDevice(Some(device));
        layer.setFramebufferOnly(true);
        layer.setOpaque(true);
        #[cfg(target_os = "macos")]
        layer.setDisplaySyncEnabled(false);
        attach(handle.as_raw(), &layer)?;
        let screen = Self {
            layer,
            plain: state(device, &library, PLAIN)?,
            wide: state(device, &library, WIDE)?,
            is_wide: Cell::new(true),
        };
        screen.set_wide(false);
        Ok(screen)
    }

    fn set_wide(&self, wide: bool) {
        if self.is_wide.replace(wide) == wide {
            return;
        }
        let name = unsafe {
            if wide {
                kCGColorSpaceExtendedLinearSRGB
            } else {
                kCGColorSpaceSRGB
            }
        };
        let colors = CGColorSpace::with_name(Some(name));
        self.layer.setPixelFormat(if wide { WIDE } else { PLAIN });
        self.layer.setColorspace(colors.as_deref());
        self.layer.setWantsExtendedDynamicRangeContent(wide);
    }

    #[cfg(target_os = "ios")]
    fn fill(&self) {
        if let Some(below) = self.layer.superlayer()
            && below.bounds() != self.layer.frame()
        {
            CATransaction::begin();
            CATransaction::setDisableActions(true);
            self.layer.setFrame(below.bounds());
            CATransaction::commit();
        }
    }

    pub fn show(&self, record: &Recorder, source: &RawTexture, [width, height]: [u32; 2]) -> Result<()> {
        let size = CGSize {
            width: f64::from(width),
            height: f64::from(height),
        };
        if self.layer.drawableSize() != size {
            self.layer.setDrawableSize(size);
        }
        #[cfg(target_os = "ios")]
        self.fill();
        let Some(drawable) = self.layer.nextDrawable() else {
            return Ok(());
        };
        let pass = MTLRenderPassDescriptor::new();
        let color = unsafe { pass.colorAttachments().objectAtIndexedSubscript(0) };
        color.setTexture(Some(&drawable.texture()));
        color.setLoadAction(MTLLoadAction::DontCare);
        color.setStoreAction(MTLStoreAction::Store);
        let encoder = record
            .commands
            .renderCommandEncoderWithDescriptor(&pass)
            .ok_or_else(missing("a render encoder"))?;
        encoder.waitForFence_beforeStages(&record.fence, MTLRenderStages::Fragment);
        encoder.setRenderPipelineState(if self.is_wide.get() {
            &self.wide
        } else {
            &self.plain
        });
        unsafe {
            encoder.setFragmentTexture_atIndex(Some(source), 0);
            encoder.drawPrimitives_vertexStart_vertexCount(MTLPrimitiveType::Triangle, 0, 3);
        }
        encoder.updateFence_afterStages(&record.fence, MTLRenderStages::Fragment);
        encoder.endEncoding();
        record
            .commands
            .presentDrawable(ProtocolObject::<dyn MTLDrawable>::from_ref(&*drawable));
        Ok(())
    }
}

impl Gpu {
    pub fn set_wide_range(&mut self, wanted: bool) -> Result<bool> {
        let Some(screen) = &self.screen else {
            return Ok(false);
        };
        self.wait_idle()?;
        screen.set_wide(wanted);
        Ok(wanted)
    }
}
