//! Treads, a game of tanks made for another player, running in this one.
//!
//! `game.rs` is the game as it was written, but for the line that names
//! the script interface and one `if` this crate's edition has no words for.
//! `next.rs` is that interface, made of this one.
//!
//! ```text
//! cargo build --release --target wasm32-unknown-unknown --example treads
//! dotlottie-pack treads.wasm -o treads.lottie examples/treads/art/*.json examples/treads/sounds/*.mp3
//! ```

#[allow(clippy::all)]
mod game;
mod next;
