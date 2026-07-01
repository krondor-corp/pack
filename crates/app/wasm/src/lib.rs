//! Pack browser islands (Yew/WASM).
//!
//! This crate is NOT a SPA. It renders small interactive widgets into
//! placeholder `<div data-island="...">` elements that the server-rendered
//! askama templates emit. `mount_all()` is exported to JS and called on load
//! and after every htmx swap; each placeholder is hydrated at most once.
//!
//! All data flows over the same `/rpc` procedures agents and the CLI use, so
//! the browser shares `pack-api`'s wire shapes — one contract, three clients.

use pack_api::tags::{GetTagsOutput, ListTagsOutput, SetTagsOutput};
use serde_json::json;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;

/// POST a JSON-RPC 2.0 call to `/rpc` and return its `result` (cookies ride
/// along — fetch is same-origin by default, so the session authenticates).
async fn rpc(method: &str, params: serde_json::Value) -> Result<serde_json::Value, String> {
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
    let resp = gloo_net::http::Request::post("/rpc")
        .header("content-type", "application/json")
        .body(body.to_string())
        .map_err(|e| e.to_string())?
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let val: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
    if let Some(err) = val.get("error") {
        if !err.is_null() {
            let msg = err
                .get("message")
                .and_then(|m| m.as_str())
                .unwrap_or("rpc error");
            return Err(msg.to_string());
        }
    }
    Ok(val
        .get("result")
        .cloned()
        .unwrap_or(serde_json::Value::Null))
}

/// (name, color) for a registered tag — used to populate the picker.
type TagInfo = (String, String);

#[derive(Properties, PartialEq)]
struct TagEditorProps {
    path: String,
}

/// Chip editor for a document or folder's own tags, with inherited tags shown
/// read-only and an autocomplete picker over the user's registered tags.
#[function_component(TagEditor)]
fn tag_editor(props: &TagEditorProps) -> Html {
    let own = use_state(Vec::<String>::new);
    let inherited = use_state(Vec::<String>::new);
    let available = use_state(Vec::<TagInfo>::new);
    let draft = use_state(String::new);
    let error = use_state(|| Option::<String>::None);
    let loading = use_state(|| true);

    // Initial load: the node's tags + the registry of pickable tags.
    {
        let (own, inherited, available, error, loading) = (
            own.clone(),
            inherited.clone(),
            available.clone(),
            error.clone(),
            loading.clone(),
        );
        let path = props.path.clone();
        use_effect_with(props.path.clone(), move |_| {
            spawn_local(async move {
                match rpc("get_tags", json!({ "path": path })).await {
                    Ok(res) => match serde_json::from_value::<GetTagsOutput>(res) {
                        Ok(out) => {
                            let inh: Vec<String> = out
                                .effective_tags
                                .into_iter()
                                .filter(|t| !out.tags.contains(t))
                                .collect();
                            own.set(out.tags);
                            inherited.set(inh);
                        }
                        Err(e) => error.set(Some(e.to_string())),
                    },
                    Err(e) => error.set(Some(e)),
                }
                if let Ok(res) = rpc("list_tags", json!({})).await {
                    if let Ok(out) = serde_json::from_value::<ListTagsOutput>(res) {
                        available.set(out.tags.into_iter().map(|t| (t.name, t.color)).collect());
                    }
                }
                loading.set(false);
            });
            || ()
        });
    }

    // Persist a new own-set, then adopt what the server returns.
    let save = {
        let (own, error) = (own.clone(), error.clone());
        let path = props.path.clone();
        Callback::from(move |next: Vec<String>| {
            let (own, error, path) = (own.clone(), error.clone(), path.clone());
            spawn_local(async move {
                match rpc("set_tags", json!({ "path": path, "tags": next })).await {
                    Ok(res) => match serde_json::from_value::<SetTagsOutput>(res) {
                        Ok(out) => own.set(out.tags),
                        Err(e) => error.set(Some(e.to_string())),
                    },
                    Err(e) => error.set(Some(e)),
                }
            });
        })
    };

    // Add a tag name to the own-set (no-op if empty/duplicate).
    let add = {
        let (own, draft, save) = (own.clone(), draft.clone(), save.clone());
        move |name: String| {
            let name = name.trim().to_string();
            draft.set(String::new());
            if name.is_empty() || own.contains(&name) {
                return;
            }
            let mut next = (*own).clone();
            next.push(name);
            save.emit(next);
        }
    };

    let remove = {
        let (own, save) = (own.clone(), save.clone());
        move |name: String| {
            let next: Vec<String> = (*own).iter().filter(|t| **t != name).cloned().collect();
            save.emit(next);
        }
    };

    // Suggestions: registered tags matching the draft, not already applied.
    let query = draft.trim().to_lowercase();
    let suggestions: Vec<TagInfo> = if query.is_empty() {
        Vec::new()
    } else {
        available
            .iter()
            .filter(|(n, _)| n.to_lowercase().contains(&query) && !own.contains(n))
            .take(8)
            .cloned()
            .collect()
    };

    let on_input = {
        let draft = draft.clone();
        Callback::from(move |e: InputEvent| {
            let v = e
                .target()
                .and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok())
                .map(|i| i.value())
                .unwrap_or_default();
            draft.set(v);
        })
    };

    let on_key = {
        let (add, draft, suggestions) = (add.clone(), draft.clone(), suggestions.clone());
        Callback::from(move |e: KeyboardEvent| {
            if e.key() == "Enter" {
                e.prevent_default();
                // Prefer the top suggestion; else whatever was typed.
                let pick = suggestions
                    .first()
                    .map(|(n, _)| n.clone())
                    .unwrap_or_else(|| (*draft).clone());
                add(pick);
            }
        })
    };

    if *loading {
        return html! { <div class="tag-island tag-island--loading">{ "…" }</div> };
    }

    html! {
        <div class="tag-island">
            <div class="tag-island__chips">
                { for own.iter().cloned().map(|name| {
                    let remove = remove.clone();
                    let n = name.clone();
                    html! {
                        <span class="tag-chip tag-chip--removable">
                            <span class="tag-chip__name">{ name }</span>
                            <button type="button" class="tag-chip__remove" aria-label="Remove"
                                    onclick={move |_: MouseEvent| remove(n.clone())}>{ "×" }</button>
                        </span>
                    }
                }) }
                { for inherited.iter().cloned().map(|name| html! {
                    <span class="tag-chip tag-chip--inherited" title="Inherited from a parent folder">
                        <span class="tag-chip__name">{ name }</span>
                    </span>
                }) }
            </div>
            <div class="tag-island__picker">
                <input type="text" class="tag-island__input" placeholder="add a tag…"
                       value={(*draft).clone()} oninput={on_input} onkeydown={on_key} />
                { if suggestions.is_empty() { html! {} } else {
                    html! {
                        <ul class="tag-island__menu">
                            { for suggestions.into_iter().map(|(name, color)| {
                                let add = add.clone();
                                let n = name.clone();
                                html! {
                                    <li class="tag-island__option"
                                        onclick={move |_: MouseEvent| add(n.clone())}>
                                        <span class="tag-island__dot" style={format!("background:{color}")}></span>
                                        { name }
                                    </li>
                                }
                            }) }
                        </ul>
                    }
                } }
            </div>
            { if let Some(msg) = (*error).clone() {
                html! { <div class="tag-island__error">{ msg }</div> }
            } else { html! {} } }
        </div>
    }
}

/// Navigate to `url`, preferring htmx (so the app shell + tree persist and the
/// URL is pushed) and falling back to a full load.
fn navigate(url: &str) {
    let win = match web_sys::window() {
        Some(w) => w,
        None => return,
    };
    if let Ok(htmx) = js_sys::Reflect::get(&win, &JsValue::from_str("htmx")) {
        if let Ok(ajax) = js_sys::Reflect::get(&htmx, &JsValue::from_str("ajax")) {
            if let Ok(func) = ajax.dyn_into::<js_sys::Function>() {
                let opts = js_sys::Object::new();
                let _ = js_sys::Reflect::set(
                    &opts,
                    &JsValue::from_str("target"),
                    &JsValue::from_str("#main-content"),
                );
                let _ = js_sys::Reflect::set(&opts, &JsValue::from_str("pushUrl"), &JsValue::TRUE);
                if func
                    .call3(
                        &htmx,
                        &JsValue::from_str("GET"),
                        &JsValue::from_str(url),
                        &opts,
                    )
                    .is_ok()
                {
                    return;
                }
            }
        }
    }
    let _ = win.location().set_href(url);
}

#[derive(Properties, PartialEq)]
struct TagFilterProps {
    /// Base path to navigate to, e.g. `/files` or `/search`.
    base: String,
    /// Extra query string carried through, e.g. `q=foo` (no leading `?`/`&`).
    query: String,
    /// Comma-separated currently-selected filter tags.
    selected: String,
}

/// Tag *filter* island: pick registered tags to filter a view. Shares the
/// editor's picker UX; on change it navigates to `{base}?{query}&tags=…`.
#[function_component(TagFilter)]
fn tag_filter(props: &TagFilterProps) -> Html {
    let selected: Vec<String> = props
        .selected
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();
    let available = use_state(Vec::<TagInfo>::new);
    let draft = use_state(String::new);

    {
        let available = available.clone();
        use_effect_with((), move |_| {
            spawn_local(async move {
                if let Ok(res) = rpc("list_tags", json!({})).await {
                    if let Ok(out) = serde_json::from_value::<ListTagsOutput>(res) {
                        available.set(out.tags.into_iter().map(|t| (t.name, t.color)).collect());
                    }
                }
            });
            || ()
        });
    }

    // Build `{base}?{query}&tags=<csv>` and navigate.
    let go = {
        let (base, query) = (props.base.clone(), props.query.clone());
        move |tags: Vec<String>| {
            let mut parts: Vec<String> = Vec::new();
            if !query.is_empty() {
                parts.push(query.clone());
            }
            if !tags.is_empty() {
                let csv = js_sys::encode_uri_component(&tags.join(",")).into();
                let csv: String = csv;
                parts.push(format!("tags={csv}"));
            }
            let url = if parts.is_empty() {
                base.clone()
            } else {
                format!("{base}?{}", parts.join("&"))
            };
            navigate(&url);
        }
    };

    let add = {
        let (selected, draft, go) = (selected.clone(), draft.clone(), go.clone());
        move |name: String| {
            let name = name.trim().to_string();
            draft.set(String::new());
            if name.is_empty() || selected.contains(&name) {
                return;
            }
            let mut next = selected.clone();
            next.push(name);
            go(next);
        }
    };

    let remove = {
        let (selected, go) = (selected.clone(), go.clone());
        move |name: String| {
            let next: Vec<String> = selected.iter().filter(|t| **t != name).cloned().collect();
            go(next);
        }
    };

    let query = draft.trim().to_lowercase();
    let suggestions: Vec<TagInfo> = if query.is_empty() {
        Vec::new()
    } else {
        available
            .iter()
            .filter(|(n, _)| n.to_lowercase().contains(&query) && !selected.contains(n))
            .take(8)
            .cloned()
            .collect()
    };

    let on_input = {
        let draft = draft.clone();
        Callback::from(move |e: InputEvent| {
            let v = e
                .target()
                .and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok())
                .map(|i| i.value())
                .unwrap_or_default();
            draft.set(v);
        })
    };

    let on_key = {
        let (add, draft, suggestions) = (add.clone(), draft.clone(), suggestions.clone());
        Callback::from(move |e: KeyboardEvent| {
            if e.key() == "Enter" {
                e.prevent_default();
                let pick = suggestions
                    .first()
                    .map(|(n, _)| n.clone())
                    .unwrap_or_else(|| (*draft).clone());
                add(pick);
            }
        })
    };

    html! {
        <div class="tag-island tag-island--filter">
            <div class="tag-island__chips">
                { for selected.iter().cloned().map(|name| {
                    let remove = remove.clone();
                    let n = name.clone();
                    html! {
                        <span class="tag-chip tag-chip--removable">
                            <span class="tag-chip__name">{ name }</span>
                            <button type="button" class="tag-chip__remove" aria-label="Remove"
                                    onclick={move |_: MouseEvent| remove(n.clone())}>{ "×" }</button>
                        </span>
                    }
                }) }
            </div>
            <div class="tag-island__picker">
                <input type="text" class="tag-island__input" placeholder="filter by tag…"
                       value={(*draft).clone()} oninput={on_input} onkeydown={on_key} />
                { if suggestions.is_empty() { html! {} } else {
                    html! {
                        <ul class="tag-island__menu">
                            { for suggestions.into_iter().map(|(name, color)| {
                                let add = add.clone();
                                let n = name.clone();
                                html! {
                                    <li class="tag-island__option"
                                        onclick={move |_: MouseEvent| add(n.clone())}>
                                        <span class="tag-island__dot" style={format!("background:{color}")}></span>
                                        { name }
                                    </li>
                                }
                            }) }
                        </ul>
                    }
                } }
            </div>
        </div>
    }
}

/// Mount every un-mounted island placeholder. Idempotent (guards on
/// `data-island-mounted`), so it's safe to call on load and after each htmx
/// swap. Handles both `tag-editor` and `tag-filter` islands.
#[wasm_bindgen]
pub fn mount_all() {
    let Some(doc) = web_sys::window().and_then(|w| w.document()) else {
        return;
    };

    if let Ok(nodes) = doc.query_selector_all("[data-island='tag-editor']") {
        for i in 0..nodes.length() {
            let Some(el) = take_unmounted(&nodes, i) else {
                continue;
            };
            let path = el.get_attribute("data-path").unwrap_or_default();
            yew::Renderer::<TagEditor>::with_root_and_props(el, TagEditorProps { path }).render();
        }
    }

    if let Ok(nodes) = doc.query_selector_all("[data-island='tag-filter']") {
        for i in 0..nodes.length() {
            let Some(el) = take_unmounted(&nodes, i) else {
                continue;
            };
            let props = TagFilterProps {
                base: el.get_attribute("data-base").unwrap_or_else(|| "/files".into()),
                query: el.get_attribute("data-query").unwrap_or_default(),
                selected: el.get_attribute("data-selected").unwrap_or_default(),
            };
            yew::Renderer::<TagFilter>::with_root_and_props(el, props).render();
        }
    }
}

/// Cast the `i`th node to an Element and claim it for mounting, or `None` if it
/// isn't an element or was already mounted.
fn take_unmounted(nodes: &web_sys::NodeList, i: u32) -> Option<web_sys::Element> {
    let el = nodes.item(i)?.dyn_into::<web_sys::Element>().ok()?;
    if el.get_attribute("data-island-mounted").is_some() {
        return None;
    }
    el.set_attribute("data-island-mounted", "1").ok();
    Some(el)
}
