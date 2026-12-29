pub(crate) mod native;
pub(crate) mod window;

#[allow(
    clippy::all,
    dead_code,
    non_camel_case_types,
    non_snake_case,
    non_upper_case_globals
)]
pub(crate) mod h {
    include!(concat!(env!("OUT_DIR"), "/webgpu.rs"));
}
