use crate::access::SystemAccess;
use crate::param::{RunContext, SystemParam};
use crate::world::World;
use std::any::type_name;
use std::marker::PhantomData;
use thrust_core::Result;
use thrust_jobs::Jobs;

pub trait SystemOutput {
    fn outcome(self) -> Result<()>;
}

impl SystemOutput for () {
    fn outcome(self) -> Result<()> {
        Ok(())
    }
}

impl SystemOutput for Result<()> {
    fn outcome(self) -> Self {
        self
    }
}

#[doc(hidden)]
pub unsafe trait System: Send {
    fn name(&self) -> &'static str;
    fn init(&mut self, world: &mut World, access: &mut SystemAccess, seed: u64) -> Result<()>;
    unsafe fn run(&mut self, world: *mut World, jobs: &Jobs, tick: u64) -> Result<()>;
    fn apply(&mut self, world: &mut World) -> Result<()>;
}

#[doc(hidden)]
pub trait IntoSystem<Marker> {
    fn into_system(self) -> Box<dyn System>;
}

#[doc(hidden)]
pub trait SystemFunction<Marker>: Send + 'static {
    type Param: SystemParam;
    type Output: SystemOutput;

    fn call(&mut self, param: <Self::Param as SystemParam>::Item<'_>) -> Self::Output;
}

struct ParamSystem<Marker, F: SystemFunction<Marker>> {
    function: F,
    state: Option<<F::Param as SystemParam>::State>,
    last_run: u64,
    marker: PhantomData<fn() -> Marker>,
}

unsafe impl<Marker, F: SystemFunction<Marker>> System for ParamSystem<Marker, F> {
    fn name(&self) -> &'static str {
        type_name::<F>()
    }

    fn init(&mut self, world: &mut World, access: &mut SystemAccess, seed: u64) -> Result<()> {
        self.state = Some(F::Param::init(world, access, seed)?);
        Ok(())
    }

    unsafe fn run(&mut self, world: *mut World, jobs: &Jobs, tick: u64) -> Result<()> {
        let Some(state) = &mut self.state else {
            return Ok(());
        };
        let context = RunContext {
            world: unsafe { &*world },
            jobs,
            tick,
            last_run: std::mem::replace(&mut self.last_run, tick),
        };
        let param = unsafe { F::Param::fetch(state, context) }?;
        self.function.call(param).outcome()
    }

    fn apply(&mut self, world: &mut World) -> Result<()> {
        self.state
            .as_mut()
            .map_or(Ok(()), |state| F::Param::apply(state, world))
    }
}

#[doc(hidden)]
pub struct ParamMarker<Marker>(PhantomData<Marker>);

impl<Marker: 'static, F: SystemFunction<Marker>> IntoSystem<ParamMarker<Marker>> for F {
    fn into_system(self) -> Box<dyn System> {
        Box::new(ParamSystem {
            function: self,
            state: None,
            last_run: 0,
            marker: PhantomData,
        })
    }
}

struct ExclusiveSystem<F>(F);

unsafe impl<Out: SystemOutput, F: FnMut(&mut World) -> Out + Send> System for ExclusiveSystem<F> {
    fn name(&self) -> &'static str {
        type_name::<F>()
    }

    fn init(&mut self, _: &mut World, access: &mut SystemAccess, _: u64) -> Result<()> {
        access.exclusive = true;
        Ok(())
    }

    unsafe fn run(&mut self, world: *mut World, _: &Jobs, tick: u64) -> Result<()> {
        let world = unsafe { &mut *world };
        world.tick = tick;
        (self.0)(world).outcome()
    }

    fn apply(&mut self, _: &mut World) -> Result<()> {
        Ok(())
    }
}

#[doc(hidden)]
pub struct ExclusiveMarker<Out>(PhantomData<Out>);

impl<Out: SystemOutput, F: FnMut(&mut World) -> Out + Send + 'static> IntoSystem<ExclusiveMarker<Out>> for F {
    fn into_system(self) -> Box<dyn System> {
        Box::new(ExclusiveSystem(self))
    }
}

macro_rules! system_function {
    ($($name:ident),*) => {
        #[allow(non_snake_case)]
        impl<Out, Func, $($name: SystemParam),*> SystemFunction<fn($($name,)*) -> Out> for Func
        where
            Out: SystemOutput,
            Func: Send + 'static,
            for<'a> &'a mut Func: FnMut($($name),*) -> Out + FnMut($($name::Item<'_>),*) -> Out,
        {
            type Param = ($($name,)*);
            type Output = Out;

            #[allow(clippy::too_many_arguments)]
            fn call(&mut self, ($($name,)*): ($($name::Item<'_>,)*)) -> Out {
                #[allow(clippy::too_many_arguments)]
                fn forward<Out, $($name),*>(mut function: impl FnMut($($name),*) -> Out, $($name: $name),*) -> Out {
                    function($($name),*)
                }
                forward(self, $($name),*)
            }
        }
    };
}

system_function!();
system_function!(A);
system_function!(A, B);
system_function!(A, B, C);
system_function!(A, B, C, D);
system_function!(A, B, C, D, E);
system_function!(A, B, C, D, E, F);
system_function!(A, B, C, D, E, F, G);
system_function!(A, B, C, D, E, F, G, H);
