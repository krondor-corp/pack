//! Pack browser islands (Yew/WASM).
//!
//! This crate is NOT a SPA. It renders small interactive widgets into
//! placeholder `<div data-island="...">` elements that the server-rendered
//! askama templates emit. `mount_all()` is exported to JS and called on load
//! and after every htmx swap; each placeholder is hydrated at most once.
//!
//! All data flows over the same `/rpc` procedures agents and the CLI use, so
//! the browser shares `pack-api`'s wire shapes — one contract, three clients.

use std::cell::RefCell;

use pack_api::tags::{CreateTag, GetTags, ListTags, SetTags, COLOR_PRESETS, DEFAULT_COLOR};
use serde_json::json;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;

/// (name, color) for a registered tag — used to populate the picker + color
/// the chips.
type TagInfo = (String, String);

/// Cap on rows shown in the picker menu (it scrolls; this only bounds DOM).
const MENU_CAP: usize = 50;

thread_local! {
    /// Page-lifetime cache of the tag registry. Multiple islands mount per
    /// page (editor + tree filter) and remount on every htmx swap — without
    /// this each one fires its own identical `list_tags` RPC.
    static TAG_CACHE: RefCell<Option<Vec<TagInfo>>> = const { RefCell::new(None) };
}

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
    if resp.status() == 401 {
        return Err("signed out — reload the page to sign in again".to_string());
    }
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

/// Typed RPC call over a `pack_api::Method` contract: the method name,
/// request serialization, and response parsing all come from the one
/// definition the server implements — no strings, no hand-parsing.
async fn call<M: pack_api::Method>(input: &M) -> Result<M::Output, String> {
    let params = serde_json::to_value(input).map_err(|e| e.to_string())?;
    let res = rpc(M::NAME, params).await?;
    serde_json::from_value(res).map_err(|e| e.to_string())
}

/// The registry of pickable tags, served from the page-lifetime cache.
async fn load_available() -> Vec<TagInfo> {
    if let Some(cached) = TAG_CACHE.with(|c| c.borrow().clone()) {
        return cached;
    }
    let fresh: Vec<TagInfo> = call(&ListTags::default())
        .await
        .map(|o| o.tags.into_iter().map(|t| (t.name, t.color)).collect())
        .unwrap_or_default();
    TAG_CACHE.with(|c| *c.borrow_mut() = Some(fresh.clone()));
    fresh
}

/// Record a newly-created tag in the page cache so other islands see it.
fn cache_created_tag(name: &str, color: &str) {
    TAG_CACHE.with(|c| {
        if let Some(tags) = c.borrow_mut().as_mut() {
            if !tags.iter().any(|(n, _)| n == name) {
                tags.push((name.to_string(), color.to_string()));
            }
        }
    });
}

// ---------- shared picker ----------

#[derive(Properties, PartialEq)]
struct TagPickerProps {
    /// Registered tags (name, color) to suggest from.
    available: Vec<TagInfo>,
    /// Currently-applied names, rendered as removable chips.
    selected: Vec<String>,
    placeholder: AttrValue,
    on_add: Callback<String>,
    on_remove: Callback<String>,
    /// Extra read-only chips rendered after the removable ones (inherited).
    #[prop_or_default]
    extra_chips: Html,
    /// When set, typing an unregistered name offers a "Create …" option.
    #[prop_or_default]
    on_create: Option<Callback<String>>,
}

/// The one tag-picking control: removable colored chips + an input that
/// browses all registered tags on focus, narrows as you type, and (for the
/// editor) offers to create unknown names. Every tag surface — editor and
/// filters — renders this, so the UX cannot drift between them.
#[function_component(TagPicker)]
fn tag_picker(props: &TagPickerProps) -> Html {
    let draft = use_state(String::new);
    let focused = use_state(|| false);

    let query = draft.trim().to_lowercase();
    let exact_exists = props
        .available
        .iter()
        .any(|(n, _)| n.to_lowercase() == query);
    let suggestions: Vec<TagInfo> = props
        .available
        .iter()
        .filter(|(n, _)| {
            !props.selected.contains(n) && (query.is_empty() || n.to_lowercase().contains(&query))
        })
        .take(MENU_CAP)
        .cloned()
        .collect();
    let can_create = props.on_create.is_some()
        && !query.is_empty()
        && !exact_exists
        && !props.selected.iter().any(|n| n.to_lowercase() == query);
    let menu_open = *focused && (!suggestions.is_empty() || can_create || !query.is_empty());

    let pick = {
        let (draft, on_add) = (draft.clone(), props.on_add.clone());
        Callback::from(move |name: String| {
            draft.set(String::new());
            on_add.emit(name);
        })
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
        let (pick, draft, suggestions, on_create, can_create) = (
            pick.clone(),
            draft.clone(),
            suggestions.clone(),
            props.on_create.clone(),
            can_create,
        );
        Callback::from(move |e: KeyboardEvent| {
            if e.key() != "Enter" {
                return;
            }
            e.prevent_default();
            // Only known tags are pickable; an unknown name goes through the
            // create flow (editor) or is ignored (filters) — never applied raw.
            if let Some((n, _)) = suggestions.first() {
                pick.emit(n.clone());
            } else if can_create {
                if let Some(create) = &on_create {
                    create.emit(draft.trim().to_string());
                }
            }
        })
    };

    let on_focus = {
        let focused = focused.clone();
        Callback::from(move |_: FocusEvent| focused.set(true))
    };
    let on_blur = {
        let focused = focused.clone();
        Callback::from(move |_: FocusEvent| focused.set(false))
    };

    html! {
        <div class="tag-island">
            <div class="tag-island__chips">
                { for props.selected.iter().cloned().map(|name| {
                    let color = color_of(&props.available, &name);
                    let on_remove = props.on_remove.clone();
                    let n = name.clone();
                    html! {
                        <span class="tag-chip tag-chip--removable">
                            <span class="tag-chip__dot" style={format!("background:{color}")}></span>
                            <span class="tag-chip__name">{ name }</span>
                            <button type="button" class="tag-chip__remove" aria-label="Remove"
                                    onclick={move |_: MouseEvent| on_remove.emit(n.clone())}>{ "×" }</button>
                        </span>
                    }
                }) }
                { props.extra_chips.clone() }
            </div>
            <div class="tag-island__picker">
                <input type="text" class="tag-island__input" placeholder={props.placeholder.clone()}
                       value={(*draft).clone()} oninput={on_input} onkeydown={on_key}
                       onfocus={on_focus} onblur={on_blur} />
                { if !menu_open { html! {} } else {
                    html! {
                        <ul class="tag-island__menu">
                            { for suggestions.iter().cloned().map(|(name, color)| {
                                let pick = pick.clone();
                                let n = name.clone();
                                // mousedown (with default prevented) fires before
                                // blur, so selecting doesn't close the menu first.
                                html! {
                                    <li class="tag-island__option"
                                        onmousedown={move |e: MouseEvent| { e.prevent_default(); pick.emit(n.clone()); }}>
                                        <span class="tag-island__dot" style={format!("background:{color}")}></span>
                                        { name }
                                    </li>
                                }
                            }) }
                            { if can_create {
                                let on_create = props.on_create.clone();
                                let draft_now = draft.trim().to_string();
                                let label = format!("Create \u{201c}{draft_now}\u{201d}");
                                html! {
                                    <li class="tag-island__option tag-island__option--create"
                                        onmousedown={move |e: MouseEvent| {
                                            e.prevent_default();
                                            if let Some(create) = &on_create { create.emit(draft_now.clone()); }
                                        }}>
                                        <span class="tag-island__plus">{ "+" }</span>
                                        { label }
                                    </li>
                                }
                            } else if suggestions.is_empty() {
                                html! { <li class="tag-island__hint">{ "No matching tags." }</li> }
                            } else { html! {} } }
                        </ul>
                    }
                } }
            </div>
        </div>
    }
}

// ---------- tag editor island ----------

#[derive(Properties, PartialEq)]
struct TagEditorProps {
    path: String,
    /// Initial own tags (CSV, server-rendered) — first paint matches the
    /// skeleton; the get_tags round-trip below reconciles afterwards.
    tags: String,
    /// Initial inherited tags (CSV, server-rendered).
    inherited: String,
}

/// Edits a document or folder's own tags via `get_tags`/`set_tags`; inherited
/// tags render read-only. Unknown typed names open a create-tag modal.
#[function_component(TagEditor)]
fn tag_editor(props: &TagEditorProps) -> Html {
    let own = {
        let init = pack_api::tags::parse_csv(&props.tags);
        use_state(move || init)
    };
    let inherited = {
        let init = pack_api::tags::parse_csv(&props.inherited);
        use_state(move || init)
    };
    let available = use_state(Vec::<TagInfo>::new);
    let error = use_state(|| Option::<String>::None);
    // `Some(name)` while the create-tag modal is open, with its chosen swatch.
    let creating = use_state(|| Option::<String>::None);
    let create_color = use_state(|| DEFAULT_COLOR.to_string());

    {
        let (own, inherited, available, error) = (
            own.clone(),
            inherited.clone(),
            available.clone(),
            error.clone(),
        );
        let path = props.path.clone();
        use_effect_with(props.path.clone(), move |_| {
            spawn_local(async move {
                match call(&GetTags { path }).await {
                    Ok(out) => {
                        let inh: Vec<String> = out
                            .effective_tags
                            .into_iter()
                            .filter(|t| !out.tags.contains(t))
                            .collect();
                        own.set(out.tags);
                        inherited.set(inh);
                    }
                    Err(e) => error.set(Some(e)),
                }
                available.set(load_available().await);
            });
            || ()
        });
    }

    // Optimistically adopt `next` (so a second add/remove within the RPC's
    // round-trip sees it — set_tags REPLACES the whole set server-side, so a
    // stale snapshot would silently drop the in-flight tag), then persist and
    // reconcile with the server's canonical result.
    let apply = {
        let (own, error) = (own.clone(), error.clone());
        let path = props.path.clone();
        Callback::from(move |next: Vec<String>| {
            own.set(next.clone());
            let (own, error, path) = (own.clone(), error.clone(), path.clone());
            spawn_local(async move {
                match call(&SetTags { path, tags: next }).await {
                    Ok(out) => own.set(out.tags),
                    Err(e) => error.set(Some(e)),
                }
            });
        })
    };

    let on_add = {
        let (own, apply) = (own.clone(), apply.clone());
        Callback::from(move |name: String| {
            if name.is_empty() || own.contains(&name) {
                return;
            }
            let mut next = (*own).clone();
            next.push(name);
            apply.emit(next);
        })
    };

    let on_remove = {
        let (own, apply) = (own.clone(), apply.clone());
        Callback::from(move |name: String| {
            let next: Vec<String> = (*own).iter().filter(|t| **t != name).cloned().collect();
            apply.emit(next);
        })
    };

    let on_create = {
        let (creating, create_color) = (creating.clone(), create_color.clone());
        Callback::from(move |name: String| {
            create_color.set(DEFAULT_COLOR.to_string());
            creating.set(Some(name));
        })
    };

    // Create the tag via /rpc, record it in the registry cache, then apply it.
    let do_create = {
        let (available, creating, error, on_add) = (
            available.clone(),
            creating.clone(),
            error.clone(),
            on_add.clone(),
        );
        move |name: String, color: String| {
            let (available, creating, error, on_add) = (
                available.clone(),
                creating.clone(),
                error.clone(),
                on_add.clone(),
            );
            spawn_local(async move {
                let input = CreateTag {
                    name: name.clone(),
                    color: Some(color.clone()),
                    description: None,
                };
                match call(&input).await {
                    Ok(out) => {
                        let (nm, col) = (out.name, out.color);
                        cache_created_tag(&nm, &col);
                        let mut av = (*available).clone();
                        if !av.iter().any(|(n, _)| *n == nm) {
                            av.push((nm.clone(), col));
                        }
                        available.set(av);
                        creating.set(None);
                        on_add.emit(nm);
                    }
                    Err(e) => error.set(Some(e)),
                }
            });
        }
    };

    let extra_chips = html! {
        <>
        { for inherited.iter().cloned().map(|name| {
            let color = color_of(&available, &name);
            html! {
                <span class="tag-chip tag-chip--inherited" title="Inherited from a parent folder">
                    <span class="tag-chip__dot" style={format!("background:{color}")}></span>
                    <span class="tag-chip__name">{ name }</span>
                </span>
            }
        }) }
        </>
    };

    html! {
        <>
            <TagPicker
                available={(*available).clone()}
                selected={(*own).clone()}
                placeholder="add a tag…"
                on_add={on_add}
                on_remove={on_remove}
                extra_chips={extra_chips}
                on_create={Some(on_create)} />
            { if let Some(msg) = (*error).clone() {
                html! { <div class="tag-island__error">{ msg }</div> }
            } else { html! {} } }
            { if let Some(name) = (*creating).clone() {
                let confirm = {
                    let (do_create, create_color, name) =
                        (do_create.clone(), create_color.clone(), name.clone());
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
                                { for COLOR_PRESETS.iter().map(|c| {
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
        </>
    }
}

// ---------- tag filter island ----------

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

/// Filters a view by registered tags: same picker as the editor; on change it
/// navigates to `{base}?{query}&tags=…`. Only known tags apply — a typo can't
/// become a silently-empty filter.
#[function_component(TagFilter)]
fn tag_filter(props: &TagFilterProps) -> Html {
    let selected: Vec<String> = pack_api::tags::parse_csv(&props.selected);
    let available = use_state(Vec::<TagInfo>::new);

    {
        let available = available.clone();
        use_effect_with((), move |_| {
            spawn_local(async move {
                available.set(load_available().await);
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

    let on_add = {
        let (selected, go) = (selected.clone(), go.clone());
        Callback::from(move |name: String| {
            if name.is_empty() || selected.contains(&name) {
                return;
            }
            let mut next = selected.clone();
            next.push(name);
            go(next);
        })
    };

    let on_remove = {
        let (selected, go) = (selected.clone(), go.clone());
        Callback::from(move |name: String| {
            let next: Vec<String> = selected.iter().filter(|t| **t != name).cloned().collect();
            go(next);
        })
    };

    html! {
        <TagPicker
            available={(*available).clone()}
            selected={selected}
            placeholder="filter by tag…"
            on_add={on_add}
            on_remove={on_remove} />
    }
}

// ---------- island mounting ----------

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
            let tags = el.get_attribute("data-tags").unwrap_or_default();
            let inherited = el.get_attribute("data-inherited").unwrap_or_default();
            yew::Renderer::<TagEditor>::with_root_and_props(
                el,
                TagEditorProps {
                    path,
                    tags,
                    inherited,
                },
            )
            .render();
        }
    }

    if let Ok(nodes) = doc.query_selector_all("[data-island='tag-filter']") {
        for i in 0..nodes.length() {
            let Some(el) = take_unmounted(&nodes, i) else {
                continue;
            };
            let props = TagFilterProps {
                base: el
                    .get_attribute("data-base")
                    .unwrap_or_else(|| "/files".into()),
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
    // Placeholders ship a server-rendered skeleton (see
    // templates/partials/tag_filter.html) so the layout doesn't jump while
    // the bundle loads; Yew renders alongside existing children rather than
    // replacing them, so clear the skeleton before mounting.
    el.set_inner_html("");
    Some(el)
}
