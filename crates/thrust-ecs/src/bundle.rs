use crate::component::{Component, ComponentId};
use crate::world::World;

pub trait BundleSink {
    fn put<T: Component>(&mut self, value: T);
}

pub unsafe trait Bundle: Send + 'static {
    #[doc(hidden)]
    fn ids(world: &mut World, ids: &mut Vec<ComponentId>);
    #[doc(hidden)]
    fn write(self, sink: &mut impl BundleSink);
}

unsafe impl<T: Component> Bundle for T {
    fn ids(world: &mut World, ids: &mut Vec<ComponentId>) {
        ids.push(world.component::<T>());
    }

    fn write(self, sink: &mut impl BundleSink) {
        sink.put(self);
    }
}

macro_rules! tuple_bundle {
    ($($name:ident),*) => {
        #[allow(non_snake_case, unused_variables)]
        unsafe impl<$($name: Bundle),*> Bundle for ($($name,)*) {
            fn ids(world: &mut World, ids: &mut Vec<ComponentId>) {
                $($name::ids(world, ids);)*
            }

            fn write(self, sink: &mut impl BundleSink) {
                let ($($name,)*) = self;
                $($name.write(sink);)*
            }
        }
    };
}

tuple_bundle!();
tuple_bundle!(A);
tuple_bundle!(A, B);
tuple_bundle!(A, B, C);
tuple_bundle!(A, B, C, D);
tuple_bundle!(A, B, C, D, E);
tuple_bundle!(A, B, C, D, E, F);
tuple_bundle!(A, B, C, D, E, F, G);
tuple_bundle!(A, B, C, D, E, F, G, H);
