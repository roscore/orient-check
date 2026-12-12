//! Browser front end (wasm only): WebGL2 rendering, DOM panels and input handling.

mod app;
mod dom;
mod gl;
mod input;
mod png;
mod ui;

/// Entry point called from main when the wasm module starts.
pub fn start() {
    std::panic::set_hook(Box::new(|info| dom::log_error(&format!("orient-check panic: {}", info))));
    let canvas = dom::by_id("gl").and_then(|e| wasm_bindgen::JsCast::dyn_into::<web_sys::HtmlCanvasElement>(e).ok());
    let Some(canvas) = canvas else {
        dom::log_error("canvas element #gl is missing");
        return;
    };
    let shared = app::App::new(canvas);
    input::wire(&shared);
    app::boot(&shared);
}
