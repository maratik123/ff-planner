#![warn(clippy::all, rust_2018_idioms)]

mod app;
pub(crate) mod buildings;
mod canvas;
mod drag_session;
mod frame_cache;
pub(crate) mod hierarchy;
pub(crate) mod history;
mod migrate;
mod panels;
pub(crate) mod placement;
mod selection;
mod shortcuts;
pub(crate) mod spatial;
#[cfg(test)]
pub(crate) mod test_logging;
mod transfer;
pub(crate) mod validation;
pub use app::TemplateApp;
