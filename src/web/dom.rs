//! Small DOM helpers (wasm only).

use wasm_bindgen::convert::FromWasmAbi;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{AddEventListenerOptions, Document, Element, EventTarget, HtmlElement, HtmlInputElement, Window};

pub fn window() -> Window {
    web_sys::window().expect("no window")
}

pub fn document() -> Document {
    window().document().expect("no document")
}

pub fn by_id(id: &str) -> Option<Element> {
    document().get_element_by_id(id)
}

pub fn html_by_id(id: &str) -> Option<HtmlElement> {
    by_id(id).and_then(|e| e.dyn_into::<HtmlElement>().ok())
}

pub fn set_text(id: &str, text: &str) {
    if let Some(e) = by_id(id) {
        e.set_text_content(Some(text));
    }
}

pub fn set_html(id: &str, html: &str) {
    if let Some(e) = by_id(id) {
        e.set_inner_html(html);
    }
}

pub fn set_class_name(id: &str, class: &str) {
    if let Some(e) = by_id(id) {
        e.set_class_name(class);
    }
}

pub fn set_class_on(id: &str, class: &str, on: bool) {
    if let Some(e) = by_id(id) {
        let _ = e.class_list().toggle_with_force(class, on);
    }
}

pub fn set_style(id: &str, prop: &str, value: &str) {
    if let Some(e) = html_by_id(id) {
        let _ = e.style().set_property(prop, value);
    }
}

pub fn remove_attr(id: &str, name: &str) {
    if let Some(e) = by_id(id) {
        let _ = e.remove_attribute(name);
    }
}

/// Toggle a class on the body element.
pub fn set_body_class(class: &str, on: bool) {
    if let Some(b) = document().body() {
        let _ = b.class_list().toggle_with_force(class, on);
    }
}

pub fn set_hidden(id: &str, hidden: bool) {
    if let Some(e) = html_by_id(id) {
        e.set_hidden(hidden);
    }
}

pub fn set_attr(id: &str, name: &str, value: &str) {
    if let Some(e) = by_id(id) {
        let _ = e.set_attribute(name, value);
    }
}

pub fn set_input_value(id: &str, value: &str) {
    if let Some(e) = by_id(id).and_then(|e| e.dyn_into::<HtmlInputElement>().ok()) {
        e.set_value(value);
    }
}

/// All elements matching a selector.
pub fn query_all(selector: &str) -> Vec<Element> {
    let mut out = Vec::new();
    if let Ok(list) = document().query_selector_all(selector) {
        for i in 0..list.length() {
            if let Some(e) = list.item(i).and_then(|n| n.dyn_into::<Element>().ok()) {
                out.push(e);
            }
        }
    }
    out
}

/// Add an event listener whose closure lives for the rest of the page's life.
pub fn on<E>(target: &EventTarget, name: &str, mut f: impl FnMut(E) + 'static)
where
    E: FromWasmAbi + 'static,
{
    let cb = Closure::<dyn FnMut(E)>::new(move |e: E| f(e));
    let _ = target.add_event_listener_with_callback(name, cb.as_ref().unchecked_ref());
    cb.forget();
}

/// Like "on", for a wheel listener that may call prevent_default (so it must not be passive).
pub fn on_active<E>(target: &EventTarget, name: &str, mut f: impl FnMut(E) + 'static)
where
    E: FromWasmAbi + 'static,
{
    let cb = Closure::<dyn FnMut(E)>::new(move |e: E| f(e));
    let opts = AddEventListenerOptions::new();
    opts.set_passive(false);
    let _ = target.add_event_listener_with_callback_and_add_event_listener_options(name, cb.as_ref().unchecked_ref(), &opts);
    cb.forget();
}

pub fn set_timeout(ms: i32, f: impl FnOnce() + 'static) -> Option<i32> {
    let cb = Closure::once_into_js(f);
    window().set_timeout_with_callback_and_timeout_and_arguments_0(cb.unchecked_ref(), ms).ok()
}

pub fn clear_timeout(handle: i32) {
    window().clear_timeout_with_handle(handle);
}

pub fn raf(f: impl FnOnce() + 'static) {
    let cb = Closure::once_into_js(f);
    let _ = window().request_animation_frame(cb.unchecked_ref());
}

/// Milliseconds on the page's high resolution clock.
pub fn now() -> f64 {
    window().performance().map(|p| p.now()).unwrap_or(0.0)
}

/// Set a CSS custom property on the root element.
pub fn root_var(name: &str, value: &str) {
    if let Some(root) = document().document_element().and_then(|e| e.dyn_into::<HtmlElement>().ok()) {
        let _ = root.style().set_property(name, value);
    }
}

/// Bounding box of an element in CSS pixels: (left, top, width, height); zeros when it is missing or not displayed.
pub fn rect_of(id: &str) -> (f64, f64, f64, f64) {
    match by_id(id) {
        Some(e) => {
            let r = e.get_bounding_client_rect();
            (r.left(), r.top(), r.width(), r.height())
        }
        None => (0.0, 0.0, 0.0, 0.0),
    }
}

/// Escape text for use inside HTML.
pub fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\u{22}' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

pub fn log_error(msg: &str) {
    web_sys::console::error_1(&JsValue::from_str(msg));
}
