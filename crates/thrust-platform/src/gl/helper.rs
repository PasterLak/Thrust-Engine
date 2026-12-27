use super::GlContext;
use thrust_core::Result;

#[cfg(target_os = "linux")]
mod shared {
    use super::super::{Config, Display, GlContext, GlDisplay, GlFlavor, Owner, failed, hidden};
    use glutin::context::{ContextApi, ContextAttributesBuilder, GlProfile, Version};
    use glutin::context::{NotCurrentContext, PossiblyCurrentContext};
    use std::rc::Rc;
    use thrust_core::Result;

    pub struct Shared {
        context: NotCurrentContext,
        display: Display,
        chosen: Config,
        flavor: GlFlavor,
    }

    pub fn share(parent: &GlContext) -> Result<Option<Shared>> {
        let api = match parent.flavor {
            GlFlavor::Desktop => ContextApi::OpenGl(Some(Version::new(3, 3))),
            GlFlavor::Embedded => ContextApi::Gles(Some(Version::new(3, 0))),
        };
        let attributes = ContextAttributesBuilder::new()
            .with_profile(GlProfile::Core)
            .with_context_api(api)
            .with_sharing(&*parent.context)
            .build(None);
        let context = unsafe { parent.display.create_context(&parent.chosen, &attributes) };
        Ok(Some(Shared {
            context: context.map_err(failed("create helper context"))?,
            display: parent.display.clone(),
            chosen: parent.chosen.clone(),
            flavor: parent.flavor,
        }))
    }

    pub fn begin(shared: Shared) -> Result<GlContext> {
        let context = match shared.context {
            NotCurrentContext::Egl(context) => context.make_current_surfaceless(),
        }
        .map_err(failed("make helper current"))?;
        Ok(GlContext {
            surface: None,
            context: Rc::new(PossiblyCurrentContext::Egl(context)),
            display: shared.display,
            chosen: shared.chosen,
            flavor: shared.flavor,
            size: [0; 2],
            _owner: Rc::new(Owner::Hidden {
                _anchor: hidden::Anchor,
            }),
        })
    }
}

#[cfg(not(target_os = "linux"))]
mod shared {
    use super::GlContext;
    use thrust_core::Result;

    pub enum Shared {}

    pub fn share(_: &GlContext) -> Result<Option<Shared>> {
        Ok(None)
    }

    pub fn begin(shared: Shared) -> Result<GlContext> {
        match shared {}
    }
}

pub struct GlHelper(shared::Shared);

impl GlContext {
    pub fn helper(&self) -> Result<Option<GlHelper>> {
        Ok(shared::share(self)?.map(GlHelper))
    }
}

impl GlHelper {
    pub fn begin(self) -> Result<GlContext> {
        shared::begin(self.0)
    }
}
