//! The engine of the web: the browser's own WebAssembly.

use std::cell::{RefCell, UnsafeCell};
use std::marker::PhantomData;
use std::rc::Rc;

use js_sys::{Array, BigInt, Function, Object, Reflect, Uint8Array, WebAssembly};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;

use super::host::{self, Delivery, Host};
use super::meter;
use super::{
    Error, Limits, MachineCommand, MachineEvent, PointerKind, Reply, ScriptEvent, Workers,
};
use crate::Player;

const MODULE: &str = "dotlottie";

/// The script's memory during one call. It belongs to another WebAssembly
/// instance, so bytes are copied out of it and back into it.
pub(super) struct Mem<'a> {
    view: Option<Uint8Array>,
    copies: UnsafeCell<Vec<Box<[u8]>>>,
    call: PhantomData<&'a mut ()>,
}

impl Mem<'_> {
    fn of(memory: Option<&WebAssembly::Memory>) -> Self {
        Self {
            // Made for each call: growing the memory detaches older views.
            view: memory.map(|memory| Uint8Array::new(&memory.buffer())),
            copies: UnsafeCell::new(Vec::new()),
            call: PhantomData,
        }
    }

    fn range(&self, ptr: u32, len: usize) -> Option<Uint8Array> {
        let view = self.view.as_ref()?;
        let end = ptr.checked_add(u32::try_from(len).ok()?)?;
        (end <= view.length()).then(|| view.subarray(ptr, end))
    }

    pub(super) fn bytes(&self, ptr: u32, len: u32) -> Option<&[u8]> {
        let copy = self.range(ptr, len as usize)?.to_vec().into_boxed_slice();
        // SAFETY: copies are only ever added while `self` lives, and a box
        // keeps its bytes in place when the list holding it grows.
        unsafe {
            let copies = &mut *self.copies.get();
            copies.push(copy);
            let bytes: *const [u8] = &**copies.last()?;
            Some(&*bytes)
        }
    }

    pub(super) fn put(&mut self, ptr: u32, bytes: &[u8]) -> bool {
        match self.range(ptr, bytes.len()) {
            Some(target) => {
                target.copy_from(bytes);
                true
            }
            None => false,
        }
    }
}

struct State {
    host: Host,
    memory: Option<WebAssembly::Memory>,
    // The budget the script counts down as it runs.
    fuel: Option<WebAssembly::Global>,
}

impl State {
    fn fuel(&self) -> i64 {
        self.fuel
            .as_ref()
            .and_then(|fuel| i64::try_from(BigInt::unchecked_from_js(fuel.value())).ok())
            .unwrap_or(0)
    }

    fn set_fuel(&self, units: i64) {
        if let Some(fuel) = &self.fuel {
            fuel.set_value(&BigInt::from(units).into());
        }
    }

    // Takes the fuel a host function asked for on top of what the script counted.
    fn settle(&mut self) {
        let charge = std::mem::take(&mut self.host.charge);
        if charge != 0 {
            self.set_fuel(self.fuel().saturating_sub_unsigned(charge));
        }
    }
}

type Shared = Rc<RefCell<State>>;

fn set(object: &Object, key: &str, value: &JsValue) {
    let _ = Reflect::set(object, &JsValue::from_str(key), value);
}

// A closure handed to JavaScript is freed when its function is collected.
macro_rules! link {
    ($( $kind:ident $name:ident($($arg:ident: $ty:ty),*) $(-> $ret:ty)?; )*) => {
        fn link(imports: &Object, state: &Shared) {
            $( link!(@$kind imports, state, $name($($arg: $ty),*) $(-> $ret)?); )*
        }
    };
    (@plain $imports:ident, $state:ident, $name:ident($($arg:ident: $ty:ty),*) $(-> $ret:ty)?) => {{
        let state = Rc::clone($state);
        let function = Closure::<dyn FnMut($($ty),*) $(-> $ret)?>::new(move |$($arg: $ty),*| {
            let state = &mut *state.borrow_mut();
            let result = host::$name(&mut state.host $(, $arg)*);
            state.settle();
            result
        });
        set($imports, stringify!($name), &function.into_js_value());
    }};
    (@mem $imports:ident, $state:ident, $name:ident($($arg:ident: $ty:ty),*) $(-> $ret:ty)?) => {{
        let state = Rc::clone($state);
        let function = Closure::<dyn FnMut($($ty),*) $(-> $ret)?>::new(move |$($arg: $ty),*| {
            let state = &mut *state.borrow_mut();
            let mut memory = Mem::of(state.memory.as_ref());
            let result = host::$name(&mut state.host, &mut memory $(, $arg)*);
            state.settle();
            result
        });
        set($imports, stringify!($name), &function.into_js_value());
    }};
}

host::imports!(link);

// ── Script ───────────────────────────────────────────────────────────────

const REPLIES_PER_UPDATE: usize = 256;

pub(crate) struct Script {
    state: Shared,
    update: Option<Function>,
    pointer: Option<Function>,
    resize: Option<Function>,
    message: Option<Function>,
    worker_message: Option<Function>,
    key: Option<Function>,
    animation: Option<Function>,
    machine: Option<Function>,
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

fn classify(error: &JsValue) -> Error {
    if error.is_instance_of::<WebAssembly::CompileError>() {
        Error::InvalidModule
    } else if error.is_instance_of::<WebAssembly::LinkError>() {
        Error::UnknownImport
    } else {
        Error::Trap
    }
}

impl Script {
    /// Compiles `wasm`, then runs its start function and `dl_init` on `player`.
    pub(crate) fn load(player: &mut Player, wasm: &[u8], limits: Limits) -> Result<Self, Error> {
        // Only a valid module is certain not to reach the budget it is given.
        if !WebAssembly::validate(&Uint8Array::from(wasm).into()).unwrap_or(false) {
            return Err(Error::InvalidModule);
        }
        let metered =
            meter::instrument(wasm, limits.init_fuel, limits.memory).ok_or(Error::InvalidModule)?;
        let module = WebAssembly::Module::new(&Uint8Array::from(&metered[..]).into())
            .map_err(|_| Error::InvalidModule)?;
        let workers = Workers::for_module(module.clone(), limits.workers, limits.worker_fuel);
        let state = Rc::new(RefCell::new(State {
            host: Host::new(workers),
            memory: None,
            fuel: None,
        }));
        let (imports, functions) = (Object::new(), Object::new());
        link(&functions, &state);
        set(&imports, MODULE, &functions);

        state.borrow_mut().host.attach(player);
        let started = Self::start(&state, &module, &imports);
        state.borrow_mut().host.detach();
        let exports = started.map_err(|error| match state.borrow().fuel() < 0 {
            true => Error::OutOfFuel,
            false => classify(&error),
        })?;

        let export = |name: &str| {
            Reflect::get(&exports, &JsValue::from_str(name))
                .ok()
                .and_then(|value| value.dyn_into::<Function>().ok())
        };
        Ok(Self {
            update: export("dl_update"),
            pointer: export("dl_pointer"),
            resize: export("dl_resize"),
            message: export("dl_message"),
            worker_message: export("dl_worker_message"),
            key: export("dl_key"),
            animation: export("dl_animation"),
            machine: export("dl_machine"),
            call_fuel: limits.call_fuel,
            spent: 0,
            state,
            stopped: None,
            seen: view_of(player),
        })
    }

    fn start(
        state: &Shared,
        module: &WebAssembly::Module,
        imports: &Object,
    ) -> Result<Object, JsValue> {
        // The start function may already call the runtime, before the memory
        // can be had from the instance.
        let instance = WebAssembly::Instance::new(module, imports)?;
        let exports = instance.exports();
        let get = |name: &str| Reflect::get(&exports, &JsValue::from_str(name));
        state.borrow_mut().memory = get("memory")?.dyn_into().ok();
        state.borrow_mut().fuel = get(meter::FUEL)?.dyn_into().ok();
        if let Ok(init) = get("dl_init")?.dyn_into::<Function>() {
            init.call0(&JsValue::NULL)?;
        }
        Ok(exports)
    }

    fn call(&mut self, player: &mut Player, function: Option<&Function>, params: &[JsValue]) {
        let Some(function) = function else {
            return;
        };
        if self.stopped.is_some() {
            return;
        }
        self.state.borrow_mut().host.attach(player);
        self.state
            .borrow()
            .set_fuel(self.call_fuel.min(i64::MAX as u64) as i64);
        let params: Array = params.iter().collect();
        let result = function.apply(&JsValue::NULL, &params);
        let state = &mut *self.state.borrow_mut();
        state.host.detach();
        state.host.charge = 0;
        if result.is_err() {
            let error = match state.fuel() < 0 {
                true => Error::OutOfFuel,
                false => Error::Trap,
            };
            self.stopped = Some(error);
            state.host.report(ScriptEvent::Stopped(error));
        }
    }

    pub(crate) fn update(&mut self, player: &mut Player, seconds: f32) {
        let view = view_of(player);
        if view != self.seen {
            self.seen = view;
            let (width, height) = view.0;
            let resize = self.resize.clone();
            self.call(player, resize.as_ref(), &[width.into(), height.into()]);
        }
        self.deliver(player);
        let deliveries = self.state.borrow_mut().host.deliveries(player);
        for delivery in deliveries {
            match delivery {
                Delivery::Animation(node, kind, loops) => {
                    let function = self.animation.clone();
                    self.call(
                        player,
                        function.as_ref(),
                        &[node.into(), kind.into(), loops.into()],
                    );
                }
                Delivery::Machine(event, text) => {
                    self.state.borrow_mut().host.set_inbox(text.as_bytes());
                    let function = self.machine.clone();
                    self.call(
                        player,
                        function.as_ref(),
                        &[(event as u32).into(), (text.len() as u32).into()],
                    );
                }
            }
        }
        let update = self.update.clone();
        self.call(player, update.as_ref(), &[seconds.into()]);
        let budget = self.call_fuel.min(i64::MAX as u64) as i64;
        self.spent = budget.saturating_sub(self.state.borrow().fuel()).max(0) as u64;
    }

    pub(crate) fn spent(&self) -> u64 {
        self.spent
    }

    // Hands the script what its workers answered since the last update.
    fn deliver(&mut self, player: &mut Player) {
        for _ in 0..REPLIES_PER_UPDATE {
            let next = self.state.borrow_mut().host.workers.poll();
            match next {
                Some((worker, Reply::Message(answer))) => {
                    self.state.borrow_mut().host.set_inbox(&answer);
                    let function = self.worker_message.clone();
                    self.call(
                        player,
                        function.as_ref(),
                        &[worker.into(), (answer.len() as u32).into()],
                    );
                }
                Some((worker, Reply::Stopped(why))) => {
                    let host = &mut self.state.borrow_mut().host;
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
        let pointer = self.pointer.clone();
        self.call(
            player,
            pointer.as_ref(),
            &[(kind as u32).into(), x.into(), y.into(), id.into()],
        );
    }

    pub(crate) fn message(&mut self, player: &mut Player, message: &[u8]) {
        self.state.borrow_mut().host.set_inbox(message);
        let function = self.message.clone();
        self.call(player, function.as_ref(), &[(message.len() as u32).into()]);
    }

    pub(crate) fn key(&mut self, player: &mut Player, down: bool, key: &str) {
        self.state.borrow_mut().host.set_inbox(key.as_bytes());
        let function = self.key.clone();
        self.call(
            player,
            function.as_ref(),
            &[(down as u32).into(), (key.len() as u32).into()],
        );
    }

    #[cfg_attr(not(feature = "state-machines"), allow(dead_code))]
    pub(crate) fn machine_commands(&mut self) -> Vec<MachineCommand> {
        std::mem::take(&mut self.state.borrow_mut().host.machine)
    }

    #[cfg_attr(not(feature = "state-machines"), allow(dead_code))]
    pub(crate) fn hear_machine(&mut self, event: MachineEvent, text: &str) {
        self.state.borrow_mut().host.hear_machine(event, text);
    }

    pub(crate) fn poll_event(&mut self) -> Option<ScriptEvent> {
        self.state.borrow_mut().host.events.pop_front()
    }

    /// Why the script stopped, if it did.
    pub(crate) fn stopped(&self) -> Option<Error> {
        self.stopped
    }
}
