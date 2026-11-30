# softbuffer 0.4.8, patched for Flair

An unmodified copy of [softbuffer 0.4.8](https://crates.io/crates/softbuffer)
(MIT or Apache-2.0, see the license files) with a single change:
`src/backends/wayland/buffer.rs` creates its buffers as `wl_shm::Format::Argb8888`
instead of `Xrgb8888` (twice). Without it, the transparent parts of Flair's
window are black under Wayland with the software renderer (tiny-skia).

The benchmark target was removed from `Cargo.toml` (its files are not copied).

To drop this copy: remove `[patch.crates-io]` from the root `Cargo.toml` once
softbuffer supports transparency on Wayland, or once Iced asks for it.
