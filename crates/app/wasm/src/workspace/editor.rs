//! The document editor: Milkdown (Crepe) for the text, a yrs document for
//! sync. The bundle (`static/milkdown/`, built from `vendor/milkdown`) owns
//! everything that touches the editor's DOM; this owns loading, saving and
//! remote changes.
//!
//! Saving sends the editor's markdown through the document's live room
//! (`PUT /_sync/:id`), never around it, so an agent's edit and an open
//! editor see each other. [`Saver`] decides what is sent and when.

use std::cell::RefCell;
use std::rc::Rc;

use base64::Engine;
use gloo_timers::callback::Timeout;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;

use super::dom::{self, Listener};
use crate::crdt;
use crate::model::Saver;

/// How long typing may pause before it is sent.
const SAVE_DEBOUNCE_MS: u32 = 800;
/// The largest body sent with `keepalive` (browsers cap the total at 64 KiB).
const KEEPALIVE_MAX_BYTES: usize = 60_000;
/// How long to wait before retrying a failed save.
const SAVE_RETRY_MS: u32 = 5_000;

#[wasm_bindgen(inline_js = r#"
let loaded;
// The bundle is fetched on the first document opened, not with the page.
export async function mount_editor(el, markdown, opts) {
  loaded ??= import("/static/milkdown/milkdown.js");
  return (await loaded).mount(el, markdown, opts);
}
"#)]
extern "C" {
    #[wasm_bindgen(catch)]
    async fn mount_editor(
        el: &web_sys::Element,
        markdown: &str,
        opts: &JsValue,
    ) -> Result<JsValue, JsValue>;

    /// A mounted editor, as the bundle's `mount` returns it.
    type Handle;
    #[wasm_bindgen(method, js_name = getMarkdown)]
    fn get_markdown(this: &Handle) -> String;
    #[wasm_bindgen(method, js_name = setReadOnly)]
    fn set_read_only(this: &Handle, locked: bool);
    #[wasm_bindgen(method)]
    fn destroy(this: &Handle) -> js_sys::Promise;
}

/// A document's text as the editor takes it. With `fields_shown` (the
/// document's frontmatter is shown as fields above the editor), that is the
/// frontmatter block it opens with, which the editor would rewrite as a
/// rule and a heading, and the rest, which the editor shows. Otherwise the
/// editor shows all of it.
fn split(text: &str, fields_shown: bool) -> (String, String) {
    let parts = fields_shown
        .then(|| pack_api::skills::split_frontmatter(text))
        .flatten();
    match parts {
        Some((front, body)) => (
            front.to_string(),
            body.trim_start_matches(['\n', '\r']).to_string(),
        ),
        None => (String::new(), text.to_string()),
    }
}

/// The document's text again, from its frontmatter and what the editor
/// holds.
fn join(front: &str, body: &str) -> String {
    if front.is_empty() {
        return body.to_string();
    }
    let gap = if front.ends_with('\n') { "\n" } else { "\n\n" };
    format!("{front}{gap}{body}")
}

/// What the header's save indicator shows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum SaveStatus {
    #[default]
    Idle,
    Editing,
    Saving,
    Saved,
    Failed,
    Locked,
}

impl SaveStatus {
    pub fn label(&self) -> &'static str {
        match self {
            SaveStatus::Idle => "",
            SaveStatus::Editing => "Editing…",
            SaveStatus::Saving => "Saving…",
            SaveStatus::Saved => "Saved",
            SaveStatus::Failed => "Save failed — will retry",
            SaveStatus::Locked => "🔒 Locked",
        }
    }
}

thread_local! {
    /// The open editor's "save now", for the page-level ⌘S binding.
    static SAVE_NOW: RefCell<Option<Rc<dyn Fn()>>> = const { RefCell::new(None) };
}

/// Save the open document now, if one is open.
pub fn save_now() {
    if let Some(save) = SAVE_NOW.with(|s| s.borrow().clone()) {
        save();
    }
}

/// One open document: its sync state and its mounted editor.
struct Session {
    id: String,
    doc: crdt::Doc,
    /// The document's frontmatter is shown as fields elsewhere, so it is
    /// kept out of the editor.
    fields_shown: bool,
    /// That frontmatter block. The saver tracks the text after it.
    front: String,
    saver: Saver,
    handle: Option<Handle>,
    /// Bumped on every mount, so a mount that finishes late knows it lost.
    mount_seq: u32,
    timer: Option<Timeout>,
    /// The last save failed, so the server may be missing an update: the
    /// next save sends the whole state instead of a diff that depends on it.
    resend_all: bool,
    locked: bool,
    closed: bool,
    on_status: Callback<SaveStatus>,
    on_frontmatter: Callback<()>,
    on_change: Option<Closure<dyn FnMut(String)>>,
    on_open_ref: Option<OpenRef>,
}

/// The bundle's `onOpenRef(entity, id, newTab)`.
type OpenRef = Closure<dyn FnMut(String, String, bool)>;
type Shared = Rc<RefCell<Session>>;

fn sync_url(id: &str) -> String {
    format!("/_sync/{id}")
}

/// Send unsaved text, unless a save is already in flight.
fn flush(session: &Shared, keepalive: bool) {
    let (url, bytes, on_status) = {
        let mut s = session.borrow_mut();
        s.timer = None;
        if s.locked {
            return;
        }
        // The editor reports changes a beat after they happen; ask it for
        // the text now, so a save made on the way out carries the last keys.
        let current = s.handle.as_ref().map(Handle::get_markdown);
        if let Some(current) = current {
            s.saver.edit(current);
        }
        let Some(text) = s.saver.start() else {
            return;
        };
        let diff = crdt::set_text(&s.doc, &join(&s.front, &text));
        let bytes = if s.resend_all {
            crdt::encode_state(&s.doc)
        } else {
            diff
        };
        (sync_url(&s.id), bytes, s.on_status.clone())
    };
    // Browsers refuse keepalive requests with large bodies; a big save is
    // sent the ordinary way and may not outlive a closing tab.
    let keepalive = keepalive && bytes.len() <= KEEPALIVE_MAX_BYTES;
    on_status.emit(SaveStatus::Saving);

    let session = session.clone();
    spawn_local(async move {
        let result = dom::put_bytes(&url, &bytes, keepalive).await;
        let ok = matches!(result, Ok(200..=299));
        let refused_locked = result == Ok(423);
        let (closed, more) = {
            let mut s = session.borrow_mut();
            s.saver.finish(ok);
            s.resend_all = !ok;
            (s.closed, s.saver.is_dirty())
        };
        if closed {
            // The user has already left this document: nothing will retry.
            if !ok {
                dom::toast(
                    "error",
                    "Save failed",
                    "The last edits to the document you just left were not saved.",
                );
            }
            return;
        }
        if ok {
            on_status.emit(SaveStatus::Saved);
            if more {
                flush(&session, false);
            }
        } else if refused_locked {
            on_status.emit(SaveStatus::Locked);
            dom::toast(
                "error",
                "Document is locked",
                "It was locked elsewhere. Unlock it to keep editing.",
            );
        } else {
            on_status.emit(SaveStatus::Failed);
            let detail = match result {
                Ok(status) => {
                    format!("Server returned {status}. Changes are kept and will be retried.")
                }
                Err(e) => format!("{e}. Changes are kept and will be retried."),
            };
            dom::toast("error", "Save failed", &detail);
            schedule(&session, SAVE_RETRY_MS);
        }
    });
}

fn schedule(session: &Shared, ms: u32) {
    let again = session.clone();
    let timer = Timeout::new(ms, move || flush(&again, false));
    session.borrow_mut().timer = Some(timer);
}

/// Mount (or re-mount) the editor showing `text`. What the editor reports
/// right after mounting becomes the saver's baseline.
fn mount(session: &Shared, el: web_sys::Element, text: String) {
    let (seq, opts, old, text) = {
        let mut s = session.borrow_mut();
        let (front, text) = split(&text, s.fields_shown);
        s.front = front;
        s.mount_seq += 1;
        let opts = js_sys::Object::new();
        if let Some(cb) = &s.on_change {
            let _ = js_sys::Reflect::set(&opts, &"onChange".into(), cb.as_ref());
        }
        if let Some(cb) = &s.on_open_ref {
            let _ = js_sys::Reflect::set(&opts, &"onOpenRef".into(), cb.as_ref());
        }
        let _ = js_sys::Reflect::set(&opts, &"readOnly".into(), &s.locked.into());
        (s.mount_seq, opts, s.handle.take(), text)
    };

    let session = session.clone();
    spawn_local(async move {
        if let Some(old) = old {
            let _ = wasm_bindgen_futures::JsFuture::from(old.destroy()).await;
        }
        let mounted = mount_editor(&el, &text, &opts).await;
        let handle: Handle = match mounted {
            Ok(h) => h.unchecked_into(),
            Err(e) => {
                web_sys::console::error_1(&e);
                dom::toast(
                    "error",
                    "Editor failed to load",
                    "Reload the page to try again.",
                );
                return;
            }
        };
        let mut s = session.borrow_mut();
        if s.closed || s.mount_seq != seq {
            let _ = handle.destroy();
            return;
        }
        s.saver.replaced(handle.get_markdown());
        s.handle = Some(handle);
    });
}

/// A server-sent event: apply it if it is an update to this document, and
/// re-mount the editor when it changed the text to something the editor
/// does not already show.
fn on_server_event(session: &Shared, el: &web_sys::Element, data: &str) {
    let Ok(envelope) = serde_json::from_str::<serde_json::Value>(data) else {
        return;
    };
    let event = &envelope["event"];
    let is_ours = envelope["domain"] == "DocSync"
        && event["type"] == "Update"
        && event["node_id"].as_str() == Some(session.borrow().id.as_str());
    if !is_ours {
        return;
    }
    let Some(bytes) = event["data"]
        .as_str()
        .and_then(|b64| base64::engine::general_purpose::STANDARD.decode(b64).ok())
    else {
        return;
    };

    let (text, front_changed) = {
        let mut s = session.borrow_mut();
        let (_, body_before) = split(&crdt::get_text(&s.doc), s.fields_shown);
        if crdt::apply_update(&s.doc, &bytes).is_err() {
            return;
        }
        let text = crdt::get_text(&s.doc);
        let (front, body) = split(&text, s.fields_shown);
        // The frontmatter is not in the editor: take it as it now is.
        let front_changed = s.front != front;
        s.front = front;
        // Only the frontmatter changed, our own save came back, or the
        // editor already holds this text: what it shows, and any typing
        // not yet saved, stays.
        let keep = body == body_before || s.saver.shows(&body);
        ((!keep).then_some(text), front_changed)
    };
    if front_changed {
        let on_frontmatter = session.borrow().on_frontmatter.clone();
        on_frontmatter.emit(());
    }
    let Some(text) = text else {
        return;
    };
    mount(session, el.clone(), text);
}

#[derive(Properties, PartialEq)]
pub struct EditorProps {
    /// The document's id. A different id is a different editor.
    pub id: AttrValue,
    /// The stored content, used if the live state cannot be loaded.
    pub content: AttrValue,
    pub locked: bool,
    pub on_status: Callback<SaveStatus>,
    /// The document's frontmatter is shown as fields above the editor: keep
    /// it out of the editor, and report when it changes underneath.
    #[prop_or_default]
    pub fields_shown: bool,
    #[prop_or_default]
    pub on_frontmatter: Callback<()>,
    /// A `ref:doc:<id>` link was clicked: (document id, open in a new tab).
    pub on_open_doc: Callback<(String, bool)>,
}

#[function_component(Editor)]
pub fn editor(props: &EditorProps) -> Html {
    let root = use_node_ref();
    let current: Rc<RefCell<Option<Shared>>> = use_mut_ref(|| None);

    {
        let root = root.clone();
        let current = current.clone();
        let content = props.content.clone();
        let locked = props.locked;
        let on_status = props.on_status.clone();
        let on_open_doc = props.on_open_doc.clone();
        let on_frontmatter = props.on_frontmatter.clone();
        use_effect_with(
            (props.id.clone(), props.fields_shown),
            move |(id, fields_shown)| {
                let fields_shown = *fields_shown;
                let session: Shared = Rc::new(RefCell::new(Session {
                    id: id.to_string(),
                    doc: crdt::new_doc(None),
                    fields_shown,
                    front: String::new(),
                    saver: Saver::new(String::new()),
                    handle: None,
                    mount_seq: 0,
                    timer: None,
                    resend_all: false,
                    locked,
                    closed: false,
                    on_status: on_status.clone(),
                    on_frontmatter,
                    on_change: None,
                    on_open_ref: None,
                }));
                *current.borrow_mut() = Some(session.clone());
                on_status.emit(if locked {
                    SaveStatus::Locked
                } else {
                    SaveStatus::Idle
                });

                // The editor reports text; typing arms the debounce.
                let on_change = {
                    let session = session.clone();
                    Closure::<dyn FnMut(String)>::new(move |markdown: String| {
                        let dirty = {
                            let mut s = session.borrow_mut();
                            if s.closed || s.locked {
                                return;
                            }
                            s.saver.edit(markdown)
                        };
                        if dirty {
                            session.borrow().on_status.emit(SaveStatus::Editing);
                            schedule(&session, SAVE_DEBOUNCE_MS);
                        }
                    })
                };
                let on_open_ref = Closure::<dyn FnMut(String, String, bool)>::new(
                    move |entity: String, id: String, new_tab: bool| {
                        if entity == "doc" {
                            on_open_doc.emit((id, new_tab));
                        }
                    },
                );
                {
                    let mut s = session.borrow_mut();
                    s.on_change = Some(on_change);
                    s.on_open_ref = Some(on_open_ref);
                }

                // Load the live state, then mount. The stored content is the
                // fallback when the room can't be reached.
                let el = root.cast::<web_sys::Element>();
                if let Some(el) = el.clone() {
                    let session = session.clone();
                    let fallback = content.to_string();
                    spawn_local(async move {
                        let url = sync_url(&session.borrow().id);
                        let state = dom::get_json(&url).await.ok().and_then(|json| {
                            let b64 = json["state"].as_str()?.to_string();
                            base64::engine::general_purpose::STANDARD.decode(b64).ok()
                        });
                        let text = {
                            let mut s = session.borrow_mut();
                            if s.closed {
                                return;
                            }
                            match state {
                                Some(bytes) if crdt::apply_update(&s.doc, &bytes).is_ok() => {
                                    crdt::get_text(&s.doc)
                                }
                                _ => {
                                    s.doc = crdt::new_doc(Some(&fallback));
                                    // This document was built here, not loaded:
                                    // the first save must carry all of it.
                                    s.resend_all = true;
                                    fallback
                                }
                            }
                        };
                        mount(&session, el, text);
                    });
                }

                // Remote changes arrive on the page's event stream.
                let events = web_sys::EventSource::new("/_events").ok();
                let on_message = events.as_ref().zip(el).map(|(source, el)| {
                    let session = session.clone();
                    Listener::new(source, "message", false, move |e| {
                        let data = e
                            .dyn_ref::<web_sys::MessageEvent>()
                            .and_then(|m| m.data().as_string());
                        if let Some(data) = data {
                            on_server_event(&session, &el, &data);
                        }
                    })
                });

                // Hiding or closing the tab saves at once; the request is
                // marked to outlive the page.
                let on_hide = {
                    let session = session.clone();
                    Listener::new(&dom::window(), "pagehide", false, move |_| {
                        flush(&session, true)
                    })
                };
                let on_visibility = {
                    let session = session.clone();
                    Listener::new(&dom::document(), "visibilitychange", false, move |_| {
                        if dom::document().visibility_state() == web_sys::VisibilityState::Hidden {
                            flush(&session, true);
                        }
                    })
                };

                {
                    let session = session.clone();
                    SAVE_NOW
                        .with(|s| *s.borrow_mut() = Some(Rc::new(move || flush(&session, false))));
                }

                move || {
                    SAVE_NOW.with(|s| *s.borrow_mut() = None);
                    drop((on_message, on_hide, on_visibility));
                    if let Some(source) = events {
                        source.close();
                    }
                    // Leaving the document saves what is unsaved, then stops.
                    // The page lives on, so this is an ordinary request.
                    flush(&session, false);
                    let mut s = session.borrow_mut();
                    s.closed = true;
                    s.timer = None;
                    if let Some(handle) = s.handle.take() {
                        let _ = handle.destroy();
                    }
                    *current.borrow_mut() = None;
                }
            },
        );
    }

    // Locking and unlocking flips the mounted editor in place.
    {
        let current = current.clone();
        use_effect_with(props.locked, move |locked| {
            if let Some(session) = current.borrow().clone() {
                let mut s = session.borrow_mut();
                s.locked = *locked;
                if let Some(handle) = &s.handle {
                    handle.set_read_only(*locked);
                }
                s.on_status.emit(if *locked {
                    SaveStatus::Locked
                } else {
                    SaveStatus::Idle
                });
            }
        });
    }

    html! { <div id="editor-root" class="milkdown-wrap" ref={root}></div> }
}
