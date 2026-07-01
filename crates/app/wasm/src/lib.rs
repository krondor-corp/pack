//! Pack browser islands (Yew/WASM).
//!
//! This crate is NOT a SPA. It renders small interactive widgets into
//! placeholder `<div data-island="...">` elements that the server-rendered
//! askama templates emit. `mount_all()` is exported to JS and called on load
//! and after every htmx swap; each placeholder is hydrated at most once.
//!
//! All data flows over the same `/rpc` procedures agents and the CLI use, so
//! the browser shares `pack-api`'s wire shapes — one contract, three clients.

use pack_api::tags::{CreateTagOutput, GetTagsOutput, ListTagsOutput, SetTagsOutput};
use serde_json::json;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;

/// (name, color) for a registered tag — used to populate the picker + color
/// the chips.
type TagInfo = (String, String);

const DEFAULT_COLOR: &str = "#64748b";
const COLORS: &[&str] = &[
    "#ef4444", "#f59e0b", "#10b981", "#3b82f6", "#8b5cf6", "#ec4899", "#64748b", "#14b8a6",
];

/// Look up a tag's color from the registry, defaulting to slate.
fn color_of(available: &[TagInfo], name: &str) -> String {
    available
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, c)| c.clone())
        .unwrap_or_else(|| DEFAULT_COLOR.to_string())
}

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
    Ok(val.get("result").cloned().unwrap_or(serde_json::Value::Null))
}

/// Load the registry of pickable tags via `list_tags`.
async fn load_available() -> Vec<TagInfo> {
    match rpc("list_tags", json!({})).await {
        Ok(res) => serde_json::from_value::<ListTagsOutput>(res)
            .map(|o| o.tags.into_iter().map(|t| (t.name, t.color)).collect())
            .unwrap_or_default(),
        Err(_) => Vec::new(),
    }
}

/// A removable chip with its registry color.
fn removable_chip(name: String, color: String, on_remove: Callback<String>) -> Html {
    let n = name.clone();
    html! {
        <span class="tag-chip tag-chip--removable">
            <span class="tag-chip__dot" style={format!("background:{color}")}></span>
            <span class="tag-chip__name">{ name }</span>
            <button type="button" class="tag-chip__remove" aria-label="Remove"
                    onclick={move |_: MouseEvent| on_remove.emit(n.clone())}>{ "×" }</button>
        </span>
    }
}

#[derive(Properties, PartialEq)]
struct TagEditorProps {
    path: String,
}

/// Chip editor for a document or folder's own tags. Inherited tags are shown
/// read-only; an autocomplete picker offers registered tags, and typing a new
/// name offers to create it (via a modal).
#[function_component(TagEditor)]
fn tag_editor(props: &TagEditorProps) -> Html {
    let own = use_state(Vec::<String>::new);
    let inherited = use_state(Vec::<String>::new);
    let available = use_state(Vec::<TagInfo>::new);
    let draft = use_state(String::new);
    let error = use_state(|| Option::<String>::None);
    let loading = use_state(|| true);
    // `Some(name)` while the create-tag modal is open; `create_color` is its
    // chosen swatch.
    let creating = use_state(|| Option::<String>::None);
    let create_color = use_state(|| DEFAULT_COLOR.to_string());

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
                available.set(load_available().await);
                loading.set(false);
            });
            || ()
        });
    }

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

    // Apply an existing tag name to the node.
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
        Callback::from(move |name: String| {
            let next: Vec<String> = (*own).iter().filter(|t| **t != name).cloned().collect();
            save.emit(next);
        })
    };

    // Create a brand-new tag, then apply it.
    let do_create = {
        let (available, own, save, creating, error, draft) = (
            available.clone(),
            own.clone(),
            save.clone(),
            creating.clone(),
            error.clone(),
            draft.clone(),
        );
        move |name: String, color: String| {
            let (available, own, save, creating, error, draft) = (
                available.clone(),
                own.clone(),
                save.clone(),
                creating.clone(),
                error.clone(),
                draft.clone(),
            );
            spawn_local(async move {
                match rpc("create_tag", json!({ "name": name, "color": color })).await {
                    Ok(res) => {
                        let (nm, col) = serde_json::from_value::<CreateTagOutput>(res)
                            .map(|o| (o.name, o.color))
                            .unwrap_or((name.clone(), color.clone()));
                        let mut av = (*available).clone();
                        if !av.iter().any(|(n, _)| *n == nm) {
                            av.push((nm.clone(), col));
                        }
                        available.set(av);
                        if !own.contains(&nm) {
                            let mut next = (*own).clone();
                            next.push(nm.clone());
                            save.emit(next);
                        }
                        creating.set(None);
                        draft.set(String::new());
                    }
                    Err(e) => error.set(Some(e)),
                }
            });
        }
    };

    let query = draft.trim().to_lowercase();
    let exact_exists = available.iter().any(|(n, _)| n.to_lowercase() == query);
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
    // Offer "create" when the typed name isn't a known tag and isn't applied.
    let can_create =
        !query.is_empty() && !exact_exists && !own.iter().any(|n| n.to_lowercase() == query);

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

    let open_create = {
        let (creating, create_color, draft) = (creating.clone(), create_color.clone(), draft.clone());
        Callback::from(move |_: ()| {
            create_color.set(DEFAULT_COLOR.to_string());
            creating.set(Some(draft.trim().to_string()));
        })
    };

    let on_key = {
        let (add, draft, suggestions, can_create, open_create) = (
            add.clone(),
            draft.clone(),
            suggestions.clone(),
            can_create,
            open_create.clone(),
        );
        Callback::from(move |e: KeyboardEvent| {
            if e.key() == "Enter" {
                e.prevent_default();
                if let Some((n, _)) = suggestions.first() {
                    add(n.clone());
                } else if can_create {
                    open_create.emit(());
                } else {
                    add((*draft).clone());
                }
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
                    let color = color_of(&available, &name);
                    removable_chip(name, color, remove.clone())
                }) }
                { for inherited.iter().cloned().map(|name| {
                    let color = color_of(&available, &name);
                    html! {
                        <span class="tag-chip tag-chip--inherited" title="Inherited from a parent folder">
                            <span class="tag-chip__dot" style={format!("background:{color}")}></span>
                            <span class="tag-chip__name">{ name }</span>
                        </span>
                    }
                }) }
            </div>
            <div class="tag-island__picker">
                <input type="text" class="tag-island__input" placeholder="add a tag…"
                       value={(*draft).clone()} oninput={on_input} onkeydown={on_key} />
                { if suggestions.is_empty() && !can_create { html! {} } else {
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
                            { if can_create {
                                let open_create = open_create.clone();
                                let label = format!("Create \u{201c}{}\u{201d}", draft.trim());
                                html! {
                                    <li class="tag-island__option tag-island__option--create"
                                        onclick={move |_: MouseEvent| open_create.emit(())}>
                                        <span class="tag-island__plus">{ "+" }</span>
                                        { label }
                                    </li>
                                }
                            } else { html! {} } }
                        </ul>
                    }
                } }
            </div>
            { if let Some(msg) = (*error).clone() {
                html! { <div class="tag-island__error">{ msg }</div> }
            } else { html! {} } }
            { if let Some(name) = (*creating).clone() {
                let confirm = {
                    let (do_create, create_color, name) = (do_create.clone(), create_color.clone(), name.clone());
                    Callback::from(move |_: MouseEvent| do_create(name.clone(), (*create_color).clone()))
                };
                let cancel = {
                    let creating = creating.clone();
                    Callback::from(move |_: MouseEvent| creating.set(None))
                };
                html! {
                    <div class="tag-modal-overlay" onclick={cancel.clone()}>
                        <div class="tag-modal" onclick={|e: MouseEvent| e.stop_propagation()}>
                            <div class="tag-modal__title">{ format!("Create tag \u{201c}{name}\u{201d}") }</div>
                            <div class="tag-modal__label">{ "Color" }</div>
                            <div class="tag-modal__colors">
                                { for COLORS.iter().map(|c| {
                                    let selected = *create_color == **c;
                                    let cc = c.to_string();
                                    let create_color = create_color.clone();
                                    html! {
                                        <button type="button"
                                            class={classes!("tag-modal__swatch", selected.then_some("tag-modal__swatch--sel"))}
                                            style={format!("background:{c}")}
                                            onclick={move |_: MouseEvent| create_color.set(cc.clone())}></button>
                                    }
                                }) }
                            </div>
                            <div class="tag-modal__actions">
                                <button type="button" class="tag-modal__btn" onclick={cancel}>{ "Cancel" }</button>
                                <button type="button" class="tag-modal__btn tag-modal__btn--primary" onclick={confirm}>{ "Create tag" }</button>
                            </div>
                        </div>
                    </div>
                }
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
    base: String,
    query: String,
    selected: String,
}

/// Tag *filter* island: pick registered tags to filter a view. Shares the
/// editor's picker + colored chips; on change it navigates to
/// `{base}?{query}&tags=…`.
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
                available.set(load_available().await);
            });
            || ()
        });
    }

    let go = {
        let (base, query) = (props.base.clone(), props.query.clone());
        move |tags: Vec<String>| {
            let mut parts: Vec<String> = Vec::new();
            if !query.is_empty() {
                parts.push(query.clone());
            }
            if !tags.is_empty() {
                let csv: String = js_sys::encode_uri_component(&tags.join(",")).into();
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
        Callback::from(move |name: String| {
            let next: Vec<String> = selected.iter().filter(|t| **t != name).cloned().collect();
            go(next);
        })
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
                    let color = color_of(&available, &name);
                    removable_chip(name, color, remove.clone())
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
