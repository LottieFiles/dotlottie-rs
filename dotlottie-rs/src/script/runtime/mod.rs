#[cfg(target_arch = "wasm32")]
#[path = "web.rs"]
mod engine;

#[cfg(all(
    not(target_arch = "wasm32"),
    any(
        script_wamr,
        target_os = "android",
        all(target_vendor = "apple", not(target_os = "macos"))
    )
))]
#[path = "wamr.rs"]
mod engine;

#[cfg(all(
    not(script_wamr),
    any(target_os = "macos", target_os = "linux", target_os = "windows")
))]
#[path = "wasmtime.rs"]
mod engine;

#[cfg(all(script_wamr, test))]
pub(crate) use engine::counts;
pub(crate) use engine::Vm;
