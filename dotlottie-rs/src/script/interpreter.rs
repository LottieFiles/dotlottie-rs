//! Runs scripts in the wasmi interpreter.

use wasmi::{
    Caller, Config, Engine, Instance, Linker, Memory, Module, Store, StoreLimits,
    StoreLimitsBuilder, TrapCode, TypedFunc, WasmParams,
};

use super::host::{self, Delivery, Host};
use super::{
    Error, Limits, MachineCommand, MachineEvent, PointerKind, Reply, ScriptEvent, Workers,
};
use crate::Player;

const MODULE: &str = "dotlottie";

pub(super) struct State {
    pub(super) host: Host,
    pub(super) memory: Option<Memory>,
    limits: StoreLimits,
}

fn memory_of(caller: &Caller<'_, State>) -> Option<Memory> {
    caller.data().memory.or_else(|| {
        caller
            .get_export("memory")
            .and_then(wasmi::Extern::into_memory)
    })
}

// Takes the fuel a host function asked for on top of what the engine metered.
fn settle(caller: &mut Caller<'_, State>) {
    let charge = std::mem::take(&mut caller.data_mut().host.charge);
    if charge > 0 {
        let fuel = caller.get_fuel().unwrap_or(0);
        let _ = caller.set_fuel(fuel.saturating_sub(charge));
    }
}

macro_rules! link {
    ($( $kind:ident $name:ident($($arg:ident: $ty:ty),*) $(-> $ret:ty)?; )*) => {
        pub(super) fn link(linker: &mut Linker<State>) -> Result<(), wasmi::errors::LinkerError> {
            $( link!(@$kind linker, $name($($arg: $ty),*) $(-> $ret)?); )*
            Ok(())
        }
    };
    (@plain $linker:ident, $name:ident($($arg:ident: $ty:ty),*) $(-> $ret:ty)?) => {
        $linker.func_wrap(
            MODULE,
            stringify!($name),
            |mut caller: Caller<'_, State> $(, $arg: $ty)*| $(-> $ret)? {
                let result = host::$name(&mut caller.data_mut().host $(, $arg)*);
                settle(&mut caller);
                result
            },
        )?;
    };
    (@mem $linker:ident, $name:ident($($arg:ident: $ty:ty),*) $(-> $ret:ty)?) => {
        $linker.func_wrap(
            MODULE,
            stringify!($name),
            |mut caller: Caller<'_, State> $(, $arg: $ty)*| $(-> $ret)? {
                let result = match memory_of(&caller) {
                    Some(memory) => {
                        let (data, state) = memory.data_and_store_mut(&mut caller);
                        host::$name(&mut state.host, &mut Mem(data) $(, $arg)*)
                    }
                    None => host::$name(&mut caller.data_mut().host, &mut Mem(&mut []) $(, $arg)*),
                };
                settle(&mut caller);
                result
            },
        )?;
    };
}

host::imports!(link);

pub(super) fn classify(error: &wasmi::Error) -> Error {
    match error.as_trap_code() {
        Some(TrapCode::OutOfFuel) => Error::OutOfFuel,
        Some(_) => Error::Trap,
        None => match error.kind() {
            wasmi::errors::ErrorKind::Linker(_) | wasmi::errors::ErrorKind::Instantiation(_) => {
                Error::UnknownImport
            }
            wasmi::errors::ErrorKind::Fuel(_) => Error::OutOfFuel,
            _ => Error::Trap,
        },
    }
}

/// The script's memory during one call.
pub(super) struct Mem<'a>(pub &'a mut [u8]);

impl Mem<'_> {
    pub(super) fn bytes(&self, ptr: u32, len: u32) -> Option<&[u8]> {
        let start = ptr as usize;
        self.0.get(start..start.checked_add(len as usize)?)
    }

    pub(super) fn put(&mut self, ptr: u32, bytes: &[u8]) -> bool {
        let start = ptr as usize;
        let Some(end) = start.checked_add(bytes.len()) else {
            return false;
        };
        match self.0.get_mut(start..end) {
            Some(target) => {
                target.copy_from_slice(bytes);
                true
            }
            None => false,
        }
    }
}

pub(super) fn new_store(
    engine: &Engine,
    host: Host,
    memory: usize,
    fuel: u64,
) -> Result<Store<State>, Error> {
    let mut store = Store::new(
        engine,
        State {
            host,
            memory: None,
            limits: StoreLimitsBuilder::new()
                .memory_size(memory)
                .memories(1)
                .instances(1)
                .build(),
        },
    );
    store.limiter(|state| &mut state.limits);
    store.set_fuel(fuel).map_err(|_| Error::InvalidModule)?;
    Ok(store)
}

/// How every script is run: metered, with SIMD.
pub(super) fn config() -> Config {
    let mut config = Config::default();
    config.consume_fuel(true);
    config.wasm_simd(true);
    config.wasm_relaxed_simd(false);
    config
}

// ── Script ───────────────────────────────────────────────────────────────

const REPLIES_PER_UPDATE: usize = 256;

pub(crate) struct Script {
    store: Store<State>,
    update: Option<TypedFunc<f32, ()>>,
    pointer: Option<TypedFunc<(u32, f32, f32, u32), ()>>,
    resize: Option<TypedFunc<(f32, f32), ()>>,
    message: Option<TypedFunc<u32, ()>>,
    worker_message: Option<TypedFunc<(u32, u32), ()>>,
    key: Option<TypedFunc<(u32, u32), ()>>,
    animation: Option<TypedFunc<(u32, u32, u32), ()>>,
    machine: Option<TypedFunc<(u32, u32), ()>>,
    call_fuel: u64,
    spent: u64,
    stopped: Option<Error>,
    seen: View,
}

// What decides where the stage lands on the canvas.
type View = ((u32, u32), Option<crate::scene::Affine>);

fn view_of(player: &Player) -> View {
    (player.size(), player.scene().map(|scene| scene.view()))
}

impl Script {
    /// Compiles `wasm`, then runs its start function and `dl_init` on `player`.
    pub(crate) fn load(player: &mut Player, wasm: &[u8], limits: Limits) -> Result<Self, Error> {
        let engine = Engine::new(&config());
        let module = Module::new(&engine, wasm).map_err(|_| Error::InvalidModule)?;
        let mut linker = Linker::new(&engine);
        link(&mut linker).map_err(|_| Error::InvalidModule)?;

        let workers = Workers::new(engine.clone(), module.clone(), limits);
        let mut store = new_store(&engine, Host::new(workers), limits.memory, limits.init_fuel)?;

        store.data_mut().host.attach(player);
        let started = Self::start(&mut store, &linker, &module);
        store.data_mut().host.detach();
        let instance = started?;

        Ok(Self {
            update: instance.get_typed_func(&store, "dl_update").ok(),
            pointer: instance.get_typed_func(&store, "dl_pointer").ok(),
            resize: instance.get_typed_func(&store, "dl_resize").ok(),
            message: instance.get_typed_func(&store, "dl_message").ok(),
            worker_message: instance.get_typed_func(&store, "dl_worker_message").ok(),
            key: instance.get_typed_func(&store, "dl_key").ok(),
            animation: instance.get_typed_func(&store, "dl_animation").ok(),
            machine: instance.get_typed_func(&store, "dl_machine").ok(),
            store,
            call_fuel: limits.call_fuel,
            spent: 0,
            stopped: None,
            seen: view_of(player),
        })
    }

    fn start(
        store: &mut Store<State>,
        linker: &Linker<State>,
        module: &Module,
    ) -> Result<Instance, Error> {
        let instance = linker
            .instantiate_and_start(&mut *store, module)
            .map_err(|error| classify(&error))?;
        store.data_mut().memory = instance.get_memory(&*store, "memory");
        if let Ok(init) = instance.get_typed_func::<(), ()>(&*store, "dl_init") {
            init.call(&mut *store, ())
                .map_err(|error| classify(&error))?;
        }
        Ok(instance)
    }

    fn call<P: WasmParams>(
        &mut self,
        player: &mut Player,
        function: Option<TypedFunc<P, ()>>,
        params: P,
    ) {
        let Some(function) = function else {
            return;
        };
        if self.stopped.is_some() || self.store.set_fuel(self.call_fuel).is_err() {
            return;
        }
        self.store.data_mut().host.attach(player);
        let result = function.call(&mut self.store, params);
        let host = &mut self.store.data_mut().host;
        host.detach();
        if let Err(error) = result {
            let error = classify(&error);
            self.stopped = Some(error);
            host.report(ScriptEvent::Stopped(error));
        }
    }

    pub(crate) fn update(&mut self, player: &mut Player, seconds: f32) {
        let view = view_of(player);
        if view != self.seen {
            self.seen = view;
            let (width, height) = view.0;
            self.call(player, self.resize, (width as f32, height as f32));
        }
        self.deliver(player);
        for delivery in self.store.data_mut().host.deliveries(player) {
            match delivery {
                Delivery::Animation(node, kind, loops) => {
                    self.call(player, self.animation, (node, kind, loops));
                }
                Delivery::Machine(event, text) => {
                    self.store.data_mut().host.set_inbox(text.as_bytes());
                    self.call(player, self.machine, (event as u32, text.len() as u32));
                }
            }
        }
        self.call(player, self.update, seconds);
        let left = self.store.get_fuel().unwrap_or(self.call_fuel);
        self.spent = self.call_fuel.saturating_sub(left);
    }

    pub(crate) fn spent(&self) -> u64 {
        self.spent
    }

    pub(crate) fn key(&mut self, player: &mut Player, down: bool, key: &str) {
        self.store.data_mut().host.set_inbox(key.as_bytes());
        self.call(player, self.key, (down as u32, key.len() as u32));
    }

    #[cfg_attr(not(feature = "state-machines"), allow(dead_code))]
    pub(crate) fn machine_commands(&mut self) -> Vec<MachineCommand> {
        std::mem::take(&mut self.store.data_mut().host.machine)
    }

    #[cfg_attr(not(feature = "state-machines"), allow(dead_code))]
    pub(crate) fn hear_machine(&mut self, event: MachineEvent, text: &str) {
        self.store.data_mut().host.hear_machine(event, text);
    }

    // Hands the script what its workers answered since the last update.
    fn deliver(&mut self, player: &mut Player) {
        for _ in 0..REPLIES_PER_UPDATE {
            let host = &mut self.store.data_mut().host;
            match host.workers.poll() {
                Some((worker, Reply::Message(answer))) => {
                    host.set_inbox(&answer);
                    self.call(player, self.worker_message, (worker, answer.len() as u32));
                }
                Some((worker, Reply::Stopped(why))) => {
                    host.report(ScriptEvent::Log(format!("worker {worker} stopped: {why}")));
                }
                None => return,
            }
        }
    }

    pub(crate) fn pointer(
        &mut self,
        player: &mut Player,
        kind: PointerKind,
        x: f32,
        y: f32,
        id: u32,
    ) {
        self.call(player, self.pointer, (kind as u32, x, y, id));
    }

    pub(crate) fn message(&mut self, player: &mut Player, message: &[u8]) {
        self.store.data_mut().host.set_inbox(message);
        self.call(player, self.message, message.len() as u32);
    }

    pub(crate) fn poll_event(&mut self) -> Option<ScriptEvent> {
        self.store.data_mut().host.events.pop_front()
    }

    /// Why the script stopped, if it did.
    pub(crate) fn stopped(&self) -> Option<Error> {
        self.stopped
    }
}
