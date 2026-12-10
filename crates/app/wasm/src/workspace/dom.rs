//! Browser plumbing shared by the workspace components: history, storage,
//! the page's toast and key registries, and raw fetches.

use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use yew::prelude::*;

pub fn window() -> web_sys::Window {
    web_sys::window().expect("a browser window")
}

pub fn document() -> web_sys::Document {
    window().document().expect("a document")
}

/// A franken-ui icon, as the server-rendered pages draw them.
pub fn icon(name: &'static str, ratio: &'static str) -> Html {
    html! { <uk-icon icon={name} ratio={ratio}></uk-icon> }
}

pub fn icon_class(name: &'static str, ratio: &'static str, class: &'static str) -> Html {
    html! { <uk-icon icon={name} ratio={ratio} class={class}></uk-icon> }
}

/// A click the app should handle itself: plain left button, no modifier.
/// Anything else (new tab, new window) is left to the browser.
pub fn is_plain_click(e: &MouseEvent) -> bool {
    e.button() == 0 && !e.meta_key() && !e.ctrl_key() && !e.shift_key() && !e.alt_key()
}

pub fn storage_get(key: &str) -> Option<String> {
    window().local_storage().ok()??.get_item(key).ok()?
}

/// Best effort: private browsing may refuse, and the setting just won't
/// survive a reload.
pub fn storage_set(key: &str, value: &str) {
    if let Ok(Some(storage)) = window().local_storage() {
        let _ = storage.set_item(key, value);
    }
}

pub fn location() -> (String, String) {
    let location = window().location();
    (
        location.pathname().unwrap_or_default(),
        location.search().unwrap_or_default(),
    )
}

pub fn push_url(url: &str, replace: bool) {
    if let Ok(history) = window().history() {
        let _ = if replace {
            history.replace_state_with_url(&JsValue::NULL, "", Some(url))
        } else {
            history.push_state_with_url(&JsValue::NULL, "", Some(url))
        };
    }
}

pub fn is_narrow_screen() -> bool {
    window()
        .match_media("(max-width: 768px)")
        .ok()
        .flatten()
        .is_some_and(|m| m.matches())
}

/// The `tree-hidden` class on `<html>`, which the stylesheet keys off.
pub fn tree_hidden() -> bool {
    document()
        .document_element()
        .is_some_and(|el| el.class_list().contains("tree-hidden"))
}

pub fn set_tree_hidden(hidden: bool) {
    if let Some(el) = document().document_element() {
        let _ = el.class_list().toggle_with_force("tree-hidden", hidden);
    }
    storage_set("tree-hidden", if hidden { "1" } else { "0" });
}

/// Show a toast through the page's `window.toast` (static/toast.js).
pub fn toast(level: &str, title: &str, body: &str) {
    let toast = js_sys::Reflect::get(&window(), &"toast".into()).ok();
    if let Some(f) = toast.and_then(|f| f.dyn_into::<js_sys::Function>().ok()) {
        let _ = f.call3(&JsValue::NULL, &level.into(), &title.into(), &body.into());
    }
}

/// Register a shortcut with the page's key registry (static/keys.js), which
/// also lists it in the shortcuts help. The handler lives for the page.
pub fn register_key(combo: &str, description: &str, handler: impl Fn() + 'static) {
    let Ok(keys) = js_sys::Reflect::get(&window(), &"packKeys".into()) else {
        return;
    };
    let Some(register) = js_sys::Reflect::get(&keys, &"register".into())
        .ok()
        .and_then(|f| f.dyn_into::<js_sys::Function>().ok())
    else {
        return;
    };
    let closure = Closure::<dyn Fn()>::new(handler);
    let opts = js_sys::Object::new();
    let _ = js_sys::Reflect::set(&opts, &"inInputs".into(), &JsValue::TRUE);
    let args = js_sys::Array::of4(
        &combo.into(),
        &description.into(),
        closure.as_ref().unchecked_ref(),
        &opts,
    );
    let _ = register.apply(&keys, &args);
    closure.forget();
}

/// Listen on a target for the life of the returned guard.
pub struct Listener {
    target: web_sys::EventTarget,
    event: &'static str,
    closure: Closure<dyn Fn(web_sys::Event)>,
    capture: bool,
}

impl Listener {
    pub fn new(
        target: &web_sys::EventTarget,
        event: &'static str,
        capture: bool,
        handler: impl Fn(web_sys::Event) + 'static,
    ) -> Self {
        let closure = Closure::<dyn Fn(web_sys::Event)>::new(handler);
        let _ = target.add_event_listener_with_callback_and_bool(
            event,
            closure.as_ref().unchecked_ref(),
            capture,
        );
        Listener {
            target: target.clone(),
            event,
            closure,
            capture,
        }
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = self.target.remove_event_listener_with_callback_and_bool(
            self.event,
            self.closure.as_ref().unchecked_ref(),
            self.capture,
        );
    }
}

/// GET a URL and parse the body as JSON.
pub async fn get_json(url: &str) -> Result<serde_json::Value, String> {
    let resp = gloo_net::http::Request::get(url)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.ok() {
        return Err(format!("server returned {}", resp.status()));
    }
    resp.json().await.map_err(|e| e.to_string())
}

/// PUT raw bytes; returns the status. `keepalive` lets the request outlive
/// the page, for the save made as the tab is hidden or closed.
pub async fn put_bytes(url: &str, bytes: &[u8], keepalive: bool) -> Result<u16, String> {
    let init = web_sys::RequestInit::new();
    init.set_method("PUT");
    init.set_body(&js_sys::Uint8Array::from(bytes));
    let _ = js_sys::Reflect::set(&init, &"keepalive".into(), &keepalive.into());
    let headers = web_sys::Headers::new().map_err(|_| "headers".to_string())?;
    let _ = headers.set("Content-Type", "application/octet-stream");
    init.set_headers(&headers);
    let request = web_sys::Request::new_with_str_and_init(url, &init)
        .map_err(|_| "could not build the request".to_string())?;
    let response = JsFuture::from(window().fetch_with_request(&request))
        .await
        .map_err(|_| "could not reach the server".to_string())?;
    let response: web_sys::Response = response
        .dyn_into()
        .map_err(|_| "unexpected response".to_string())?;
    Ok(response.status())
}
