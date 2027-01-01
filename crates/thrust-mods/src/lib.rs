use thrust_core::{Error, Result};
use wasmi::errors::ErrorKind;
use wasmi::{
    Config, Engine, Instance, Linker, Memory, Module, Store, StoreLimits, StoreLimitsBuilder, TrapCode,
    TypedFunc,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModLimits {
    pub code: usize,
    pub memory: usize,
    pub work: u64,
}

impl Default for ModLimits {
    fn default() -> Self {
        Self {
            code: 4 << 20,
            memory: 16 << 20,
            work: 1_000_000,
        }
    }
}

pub struct Mod {
    store: Store<StoreLimits>,
    instance: Instance,
    memory: Memory,
    room: TypedFunc<u32, u32>,
    limits: ModLimits,
    answer: Vec<u8>,
    stopped: bool,
}

fn refused(reason: impl std::fmt::Display) -> Error {
    Error::new("mods.refused", reason)
}

fn told(error: &wasmi::Error) -> Error {
    let out_of_work = matches!(error.kind(), ErrorKind::TrapCode(TrapCode::OutOfFuel));
    if out_of_work {
        Error::new("mods.too_long", "the mod did not finish within its work limit")
    } else {
        Error::new("mods.failed", error)
    }
}

impl Mod {
    pub fn load(code: &[u8], limits: ModLimits) -> Result<Self> {
        if code.len() > limits.code {
            return Err(refused(format_args!(
                "the mod has {} bytes of code, {} are allowed",
                code.len(),
                limits.code
            )));
        }
        let mut config = Config::default();
        config.consume_fuel(true);
        let engine = Engine::new(&config);
        let module = Module::new(&engine, code).map_err(refused)?;
        if let Some(import) = module.imports().next() {
            return Err(refused(format_args!(
                "the mod asks for {}.{}, mods get nothing from outside",
                import.module(),
                import.name()
            )));
        }
        let held = StoreLimitsBuilder::new()
            .memory_size(limits.memory)
            .table_elements(10_000)
            .instances(1)
            .memories(1)
            .tables(4)
            .build();
        let mut store = Store::new(&engine, held);
        store.limiter(|limits| limits);
        store.set_fuel(limits.work).map_err(refused)?;
        let instance = Linker::new(&engine)
            .instantiate_and_start(&mut store, &module)
            .map_err(|error| told(&error))?;
        let memory = instance
            .get_memory(&store, "memory")
            .ok_or_else(|| refused("the mod exports no memory"))?;
        let room = instance.get_typed_func(&store, "room").map_err(refused)?;
        Ok(Self {
            store,
            instance,
            memory,
            room,
            limits,
            answer: Vec::new(),
            stopped: false,
        })
    }

    pub fn has(&self, function: &str) -> bool {
        self.find(function).is_ok()
    }

    pub fn is_stopped(&self) -> bool {
        self.stopped
    }

    fn find(&self, function: &str) -> Result<TypedFunc<(u32, u32), u64>> {
        let found = self.instance.get_typed_func(&self.store, function);
        found.map_err(|error| {
            Error::new(
                "mods.no_function",
                format_args!("the mod has no {function}: {error}"),
            )
        })
    }

    pub fn call(&mut self, function: &str, input: &[u8]) -> Result<&[u8]> {
        if self.stopped {
            return Err(Error::new("mods.stopped", "the mod failed before, load it again"));
        }
        let function = self.find(function)?;
        let done = self.run(&function, input);
        self.stopped = done.is_err();
        done.map(|()| self.answer.as_slice())
    }

    fn run(&mut self, function: &TypedFunc<(u32, u32), u64>, input: &[u8]) -> Result<()> {
        self.answer.clear();
        let outside = || Error::new("mods.failed", "the mod names a place outside its memory");
        let length = u32::try_from(input.len()).map_err(|_| refused("the input is too long"))?;
        self.store.set_fuel(self.limits.work).map_err(refused)?;
        let place = self.room.call(&mut self.store, length);
        let place = place.map_err(|error| told(&error))?;
        self.memory
            .write(&mut self.store, place as usize, input)
            .map_err(|_| outside())?;
        let answer = function.call(&mut self.store, (place, length));
        let answer = answer.map_err(|error| told(&error))?;
        let (start, length) = ((answer >> 32) as usize, (answer & 0xFFFF_FFFF) as usize);
        let held = self.memory.data(&self.store).get(start..);
        let bytes = held.and_then(|held| held.get(..length)).ok_or_else(outside)?;
        self.answer.extend_from_slice(bytes);
        Ok(())
    }
}
