#![warn(clippy::all, rust_2018_idioms)]

mod app;
pub mod buildings;
mod canvas;
mod drag_session;
mod frame_cache;
pub mod history;
mod panels;
pub mod placement;
pub use placement::InstanceId;
mod selection;
pub mod spatial;
pub mod validation;
pub use app::TemplateApp;
