//! A window's drop shadow on Wayland compositors that leave decorations to their clients
//! (`WindowOptions::wayland_csd_shadow`).
//!
//! The shadow is four synchronized subsurfaces around the window, one a side, each wholly outside
//! it: the window's own surface, its size and its `xdg_surface` geometry stay as they are. They
//! take no input. `policy` decides whether there is one and what it looks like, `raster` paints
//! it and `wire` puts it on the display, where it changes with the window's own next commit.

pub(crate) mod policy;
pub(crate) mod raster;
pub(crate) mod wire;

pub(crate) use wire::SurfaceShadow;

#[cfg(test)]
#[path = "csd_shadow/wire_tests.rs"]
mod wire_tests;
