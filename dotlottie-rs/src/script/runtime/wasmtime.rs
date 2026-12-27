use wasmtime::{
    AsContextMut, Caller, Config, Engine, Error, Extern, Func, Global, Instance, Memory, Module,
    Store, TypedFunc, Val,
};

use crate::scene::Refused;
use crate::script::{
    host::{drain, tell, Host, OUTSIDE},
    link::{Script, FUEL, REFUEL, UPDATE},
    ScriptError,
};

const MAX_STACK: usize = 256 << 10;

struct Data {
    host: Host,
    memory: Option<Memory>,
    refused: Option<Refused>,
}

pub(crate) struct Vm {
    fuel: Global,
    instance: Instance,
    refuel: TypedFunc<i32, ()>,
    store: Store<Data>,
    update: TypedFunc<(f32, i32), ()>,
}

fn flush(mut store: impl AsContextMut<Data = Data>) -> Result<u32, Refused> {
    let memory = store.as_context_mut().data().memory.ok_or(OUTSIDE)?;
    let (bytes, data) = memory.data_and_store_mut(&mut store);

    drain(&mut data.host, bytes)
}

fn uncompiled(error: Error) -> ScriptError {
    ScriptError::Compile(format!("{error:#}"))
}

impl Vm {
    pub(crate) fn new(linked: &Script, host: Host) -> Result<Self, ScriptError> {
        let mut config = Config::new();
        config
            .signals_based_traps(false)
            .macos_use_mach_ports(false)
            .max_wasm_stack(MAX_STACK);
        let engine = Engine::new(&config).map_err(uncompiled)?;
        let module = Module::new(&engine, &linked.code).map_err(uncompiled)?;
        let data = Data {
            host,
            memory: None,
            refused: None,
        };
        let mut store = Store::new(&engine, data);
        let answer = Func::wrap(&mut store, |mut caller: Caller<'_, Data>| {
            flush(&mut caller)
                .map(|answer| answer as i32)
                .map_err(|why| {
                    caller.data_mut().refused = Some(why);
                    Error::msg(why)
                })
        });
        let imports: Vec<Extern> = module.imports().map(|_| answer.into()).collect();
        let instance = Instance::new(&mut store, &module, &imports).map_err(uncompiled)?;
        let fuel = instance.get_global(&mut store, FUEL);
        let fuel = fuel.ok_or(ScriptError::MissingExport(FUEL))?;
        store.data_mut().memory = instance.get_memory(&mut store, "memory");

        Ok(Self {
            fuel,
            refuel: instance
                .get_typed_func(&mut store, REFUEL)
                .map_err(uncompiled)?,
            update: instance
                .get_typed_func(&mut store, UPDATE)
                .map_err(uncompiled)?,
            instance,
            store,
        })
    }

    pub(crate) fn host<R>(&mut self, with: impl FnOnce(&mut Host) -> R) -> R {
        with(&mut self.store.data_mut().host)
    }

    #[cfg(test)]
    pub(crate) fn read(&self, at: u32) -> u32 {
        let at = (crate::script::mailbox::SIZE + at) as usize;
        let memory = self.store.data().memory.unwrap().data(&self.store);
        u32::from_le_bytes(memory[at..at + 4].try_into().unwrap())
    }

    pub(crate) fn drain(&mut self) -> Result<(), ScriptError> {
        flush(&mut self.store)
            .map(drop)
            .map_err(ScriptError::Refused)
    }

    pub(crate) fn tell(&mut self, at: u32, words: &[u32]) -> Result<(), ScriptError> {
        let memory = self.store.data().memory;
        memory
            .ok_or(OUTSIDE)
            .and_then(|memory| tell(memory.data_mut(&mut self.store), at, words))
            .map_err(ScriptError::Refused)
    }

    pub(crate) fn run(&mut self, name: &str, args: &[f32], fuel: i32) -> Result<(), ScriptError> {
        let Some(function) = self.instance.get_func(&mut self.store, name) else {
            return Ok(());
        };
        let args: Vec<_> = args.iter().map(|arg| Val::F32(arg.to_bits())).collect();
        let ran = self
            .refuel
            .call(&mut self.store, fuel)
            .and_then(|()| function.call(&mut self.store, &args, &mut []));

        self.finish(ran)
    }

    pub(crate) fn update(&mut self, delta: f32, fuel: i32) -> Result<(), ScriptError> {
        let ran = self.update.call(&mut self.store, (delta, fuel));

        self.finish(ran)
    }

    fn finish(&mut self, ran: Result<(), Error>) -> Result<(), ScriptError> {
        let Err(error) = ran else {
            return self.drain();
        };
        if let Some(why) = self.store.data_mut().refused.take() {
            return Err(ScriptError::Refused(why));
        }

        Err(match self.fuel.get(&mut self.store) {
            Val::I32(..0) => ScriptError::OutOfFuel,
            _ => ScriptError::Trap(format!("{error:#}")),
        })
    }
}
