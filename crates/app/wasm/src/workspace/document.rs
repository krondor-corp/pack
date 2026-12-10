//! The document pane: title, lock, the four views (edit, chunks,
//! backlinks, history) and the tag editor.

use pack_api::documents::{DocumentRef, GetDocument, GetDocumentOutput, Mv, UpdateDocument};
use pack_api::workspace::{
    Backlink, ChunkRow, ListDocumentBacklinks, ListDocumentChunks, ListDocumentVersions,
    RestoreDocumentVersion, VersionRow,
};
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;

use super::dom::{self, icon, icon_class};
use super::editor::{Editor, SaveStatus};
use crate::islands::{call, TagEditor};
use crate::model::{self, Route, View};

#[derive(Properties, PartialEq)]
pub struct DocumentProps {
    pub route: Route,
    /// Go to another route; the flag replaces the history entry.
    pub navigate: Callback<(Route, bool)>,
    /// The tree no longer matches the server (a rename happened).
    pub on_tree_changed: Callback<()>,
    pub on_status: Callback<SaveStatus>,
    pub on_new_document: Callback<()>,
}

#[derive(Clone, PartialEq)]
enum Loaded {
    Loading,
    Ready(Box<GetDocumentOutput>),
    Missing(String),
}

#[function_component(DocumentPane)]
pub fn document_pane(props: &DocumentProps) -> Html {
    let loaded = use_state(|| Loaded::Loading);
    // Bumped to re-read the document (after a restore).
    let reload = use_state(|| 0u32);

    // The path the pane wants, so a slow answer for a document the user
    // has already left is dropped.
    let wanted = use_mut_ref(|| Option::<String>::None);

    {
        let loaded = loaded.clone();
        let on_status = props.on_status.clone();
        use_effect_with((props.route.path.clone(), *reload), move |(path, _)| {
            *wanted.borrow_mut() = path.clone();
            match path.clone() {
                None => on_status.emit(SaveStatus::Idle),
                Some(path) => {
                    // Keep showing the same document while it re-reads;
                    // a different one starts from a blank pane.
                    let same = matches!(&*loaded, Loaded::Ready(d) if d.path == path);
                    if !same {
                        loaded.set(Loaded::Loading);
                    }
                    spawn_local(async move {
                        let result = call(&GetDocument {
                            document: DocumentRef::path(path.clone()),
                        })
                        .await;
                        if wanted.borrow().as_deref() != Some(path.as_str()) {
                            return;
                        }
                        loaded.set(match result {
                            Ok(doc) => Loaded::Ready(Box::new(doc)),
                            Err(e) => Loaded::Missing(e),
                        });
                    });
                }
            }
        });
    }

    if props.route.path.is_none() {
        return html! {
            <div class="editor-empty" style="display:flex;align-items:center;justify-content:center;min-height:60vh;width:100%;">
                <button type="button" class="editor-empty__cta" aria-label="Create document"
                        style="display:flex;flex-direction:column;align-items:center;gap:0.75rem;background:none;border:none;cursor:pointer;color:inherit;padding:1.5rem;"
                        onclick={props.on_new_document.reform(|_| ())}>
                    { icon("file-plus", "2.4") }
                    <span class="editor-empty__caption">{ "Create document" }</span>
                </button>
            </div>
        };
    }

    let doc = match &*loaded {
        Loaded::Loading => return html! {},
        Loaded::Missing(message) => {
            return html! {
                <div class="doc-view__empty">
                    { format!("Could not open this document: {message}") }
                </div>
            }
        }
        Loaded::Ready(doc) => doc.clone(),
    };

    let view = props.route.view;
    let set_locked = {
        let (loaded, doc) = (loaded.clone(), doc.clone());
        Callback::from(move |_: MouseEvent| {
            let (loaded, doc) = (loaded.clone(), doc.clone());
            let locked = !doc.locked;
            spawn_local(async move {
                let result = call(&UpdateDocument {
                    document: DocumentRef::id(doc.id.clone()),
                    tags: None,
                    locked: Some(locked),
                })
                .await;
                match result {
                    Ok(out) => {
                        let mut next = (*doc).clone();
                        next.locked = out.locked;
                        loaded.set(Loaded::Ready(Box::new(next)));
                    }
                    Err(e) => dom::toast("error", "Lock failed", &e),
                }
            });
        })
    };

    let tab = |target: View, icon_name: &'static str, label: &'static str, title: &'static str| {
        let route = props.route.with_view(target);
        let href = route.to_url();
        let navigate = props.navigate.clone();
        let onclick = Callback::from(move |e: MouseEvent| {
            if dom::is_plain_click(&e) {
                e.prevent_default();
                navigate.emit((route.clone(), false));
            }
        });
        html! {
            <a {href} {onclick} aria-label={label} {title}
               class={classes!("editor-tab", (view == target).then_some("editor-tab--active"))}>
                { icon(icon_name, "0.95") }
            </a>
        }
    };

    let on_open_doc = {
        let (navigate, route) = (props.navigate.clone(), props.route.clone());
        Callback::from(move |(id, new_tab): (String, bool)| {
            let (navigate, route) = (navigate.clone(), route.clone());
            spawn_local(async move {
                match call(&GetDocument {
                    document: DocumentRef::id(id),
                })
                .await
                {
                    Ok(target) => {
                        let next = route.open(Some(&target.path));
                        if new_tab {
                            let _ =
                                dom::window().open_with_url_and_target(&next.to_url(), "_blank");
                        } else {
                            navigate.emit((next, false));
                        }
                    }
                    Err(_) => dom::toast(
                        "error",
                        "Link target not found",
                        "The document this points to no longer exists.",
                    ),
                }
            });
        })
    };

    let on_restored = {
        let (reload, navigate, route) =
            (reload.clone(), props.navigate.clone(), props.route.clone());
        Callback::from(move |_| {
            reload.set(*reload + 1);
            navigate.emit((route.with_view(View::Edit), false));
        })
    };

    html! {
        <>
        <div class="editor-title-row">
            <TitleInput key={doc.id.clone()} path={doc.path.clone()} route={props.route.clone()}
                        navigate={props.navigate.clone()}
                        on_tree_changed={props.on_tree_changed.clone()} />
            <button type="button" id="lock-toggle" onclick={set_locked}
                    class={classes!("editor-tab", "editor-tab--btn", doc.locked.then_some("editor-tab--locked"))}
                    data-locked={doc.locked.to_string()}
                    aria-label={if doc.locked { "Unlock" } else { "Lock" }}
                    title={if doc.locked {
                        "Locked — edits and deletion are refused; click to unlock"
                    } else {
                        "Lock — freeze this document against edits"
                    }}>
                { icon_class("lock-open", "0.95", "lock-icon lock-icon--open") }
                { icon_class("lock", "0.95", "lock-icon lock-icon--locked") }
            </button>
            <nav class="editor-tabs" aria-label="Document views">
                { tab(View::Edit, "pencil", "Edit", "Edit") }
                { tab(View::Chunks, "layers", "Chunks", "Chunks — what the retriever sees") }
                { tab(View::Backlinks, "link", "Backlinks", "Backlinks — documents that reference this one") }
                { tab(View::History, "history", "History", "Version history") }
            </nav>
        </div>
        {
            match view {
                View::Edit => html! {
                    <>
                    <div class="editor-metadata" id="editor-metadata">
                        <TagEditor key={doc.id.clone()} path={doc.path.clone()}
                                   tags={doc.tags.join(",")}
                                   inherited={doc.effective_tags.iter()
                                       .filter(|t| !doc.tags.contains(t))
                                       .cloned().collect::<Vec<_>>().join(",")} />
                    </div>
                    <Editor key={doc.id.clone()} id={doc.id.clone()} content={doc.content.clone()}
                            locked={doc.locked} on_status={props.on_status.clone()} {on_open_doc} />
                    </>
                },
                View::Chunks => html! { <Chunks id={doc.id.clone()} /> },
                View::Backlinks => html! {
                    <Backlinks id={doc.id.clone()} route={props.route.clone()}
                               navigate={props.navigate.clone()} />
                },
                View::History => html! {
                    <History id={doc.id.clone()} locked={doc.locked} {on_restored} />
                },
            }
        }
        </>
    }
}

// ---------- title ----------

#[derive(Properties, PartialEq)]
struct TitleProps {
    path: String,
    route: Route,
    navigate: Callback<(Route, bool)>,
    on_tree_changed: Callback<()>,
}

/// The document's name, editable in place: Enter or blur renames, Escape
/// puts the old name back.
#[function_component(TitleInput)]
fn title_input(props: &TitleProps) -> Html {
    let name = model::name_of(&props.path).to_string();
    let draft = use_state(|| name.clone());
    {
        let draft = draft.clone();
        use_effect_with(name.clone(), move |name| draft.set(name.clone()));
    }

    let commit = {
        let (draft, name, path) = (draft.clone(), name.clone(), props.path.clone());
        let (route, navigate, on_tree_changed) = (
            props.route.clone(),
            props.navigate.clone(),
            props.on_tree_changed.clone(),
        );
        Callback::from(move |_: FocusEvent| {
            let target = match model::rename_target(&path, &draft) {
                Ok(Some(target)) => target,
                Ok(None) => {
                    draft.set(name.clone());
                    return;
                }
                Err(message) => {
                    dom::toast("error", "Rename failed", &message);
                    draft.set(name.clone());
                    return;
                }
            };
            let (draft, name, path) = (draft.clone(), name.clone(), path.clone());
            let (route, navigate, on_tree_changed) =
                (route.clone(), navigate.clone(), on_tree_changed.clone());
            spawn_local(async move {
                match call(&Mv {
                    document: DocumentRef::path(path),
                    new_path: target,
                })
                .await
                {
                    Ok(moved) => {
                        on_tree_changed.emit(());
                        let mut next = route.clone();
                        next.path = Some(moved.path);
                        navigate.emit((next, true));
                    }
                    Err(e) => {
                        dom::toast("error", "Rename failed", &e);
                        draft.set(name);
                    }
                }
            });
        })
    };
    let oninput = {
        let draft = draft.clone();
        Callback::from(move |e: InputEvent| {
            if let Some(input) = e
                .target()
                .and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok())
            {
                draft.set(input.value());
            }
        })
    };
    let onkeydown = {
        let (draft, name) = (draft.clone(), name.clone());
        Callback::from(move |e: KeyboardEvent| {
            let input = e
                .target()
                .and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok());
            match e.key().as_str() {
                "Enter" => {
                    e.prevent_default();
                    if let Some(input) = input {
                        let _ = input.blur();
                    }
                }
                "Escape" => {
                    draft.set(name.clone());
                    if let Some(input) = input {
                        // The blur that follows sees the old name: no rename.
                        input.set_value(&name);
                        let _ = input.blur();
                    }
                }
                _ => {}
            }
        })
    };

    html! {
        <input type="text" id="file-name" class="editor-title editor-title--input"
               value={(*draft).clone()} {oninput} {onkeydown} onblur={commit} />
    }
}

// ---------- side views ----------

/// Load a list for a document id, re-reading when the id or `epoch` changes.
#[hook]
fn use_loaded<T, F, Fut>(id: &str, epoch: u32, load: F) -> UseStateHandle<Option<Result<T, String>>>
where
    T: 'static,
    F: FnOnce(String) -> Fut + 'static,
    Fut: std::future::Future<Output = Result<T, String>> + 'static,
{
    let state = use_state(|| None);
    {
        let state = state.clone();
        use_effect_with((id.to_string(), epoch), move |(id, _)| {
            let id = id.clone();
            spawn_local(async move { state.set(Some(load(id).await)) });
        });
    }
    state
}

fn load_error(message: &str) -> Html {
    html! { <div class="doc-view__empty">{ format!("Could not load: {message}") }</div> }
}

/// `2026-12-09T23:30:00+00:00` as `2026-12-09 23:30 UTC`.
fn short_time(rfc3339: &str) -> String {
    match rfc3339.get(..16) {
        Some(head) => format!("{} UTC", head.replace('T', " ")),
        None => rfc3339.to_string(),
    }
}

#[derive(Properties, PartialEq)]
struct IdProps {
    id: String,
}

#[function_component(Chunks)]
fn chunks(props: &IdProps) -> Html {
    let state = use_loaded(&props.id, 0, |id| async move {
        call(&ListDocumentChunks {
            document: DocumentRef::id(id),
        })
        .await
        .map(|out| out.chunks)
    });
    let chunks: &Vec<ChunkRow> = match &*state {
        None => return html! {},
        Some(Err(e)) => return load_error(e),
        Some(Ok(chunks)) => chunks,
    };
    let card = |chunk: &ChunkRow| {
        let heading = if chunk.heading_path.is_empty() {
            "(root)".to_string()
        } else {
            chunk.heading_path.join(" › ")
        };
        let archived = chunk.archived_at.is_some();
        html! {
            <li class={classes!("chunk-card", archived.then_some("chunk-card--archived"))}>
                <div class="chunk-card__meta">
                    <span class="chunk-card__pos">{ format!("#{}", chunk.position) }</span>
                    if archived {
                        <span class="chunk-card__badge">{ "archived" }</span>
                    } else if !chunk.embedded {
                        <span class="chunk-card__badge" title="Found by keyword search; its vector is not written yet">
                            { "text only" }
                        </span>
                    }
                    <span class="chunk-card__tokens">{ format!("~{} tok", chunk.token_estimate) }</span>
                </div>
                <div class="chunk-card__heading">{ heading }</div>
                <pre class="chunk-card__content">{ &chunk.content }</pre>
            </li>
        }
    };
    let live: Vec<&ChunkRow> = chunks.iter().filter(|c| c.archived_at.is_none()).collect();
    let archived: Vec<&ChunkRow> = chunks.iter().filter(|c| c.archived_at.is_some()).collect();
    html! {
        <section class="doc-view doc-view--chunks">
            <p class="doc-view__hint">
                { "What search sees for this document. Rebuilt about 30 seconds after the last edit." }
            </p>
            if chunks.is_empty() {
                <div class="doc-view__empty">
                    { "No chunks yet. Indexing runs about 30 seconds after the last edit." }
                </div>
            }
            if !live.is_empty() {
                <div class="doc-view__section">
                    <h3 class="doc-view__section-title">{ format!("Live · {}", live.len()) }</h3>
                    <ol class="chunk-list">{ for live.iter().map(|c| card(c)) }</ol>
                </div>
            }
            if !archived.is_empty() {
                <div class="doc-view__section">
                    <h3 class="doc-view__section-title">{ format!("Archived · {}", archived.len()) }</h3>
                    <ol class="chunk-list">{ for archived.iter().map(|c| card(c)) }</ol>
                </div>
            }
        </section>
    }
}

#[derive(Properties, PartialEq)]
struct BacklinksProps {
    id: String,
    route: Route,
    navigate: Callback<(Route, bool)>,
}

#[function_component(Backlinks)]
fn backlinks(props: &BacklinksProps) -> Html {
    let state = use_loaded(&props.id, 0, |id| async move {
        call(&ListDocumentBacklinks {
            document: DocumentRef::id(id),
        })
        .await
        .map(|out| out.backlinks)
    });
    let backlinks: &Vec<Backlink> = match &*state {
        None => return html! {},
        Some(Err(e)) => return load_error(e),
        Some(Ok(backlinks)) => backlinks,
    };
    html! {
        <section class="doc-view doc-view--backlinks">
            <p class="doc-view__hint">
                { "Documents that reference this one via " }<code>{ "ref:doc:<id>" }</code>{ "." }
            </p>
            if backlinks.is_empty() {
                <div class="doc-view__empty">{ "No backlinks yet." }</div>
            } else {
                <ul class="backlinks__list">
                    { for backlinks.iter().map(|b| {
                        let route = props.route.open(Some(&b.path));
                        let href = route.to_url();
                        let navigate = props.navigate.clone();
                        let onclick = Callback::from(move |e: MouseEvent| {
                            if dom::is_plain_click(&e) {
                                e.prevent_default();
                                navigate.emit((route.clone(), false));
                            }
                        });
                        html! {
                            <li class="backlinks__row">
                                <a {href} {onclick} class="backlinks__link">
                                    { icon_class("file-text", "0.7", "backlinks__icon") }
                                    <span class="backlinks__name">{ &b.name }</span>
                                    <span class="backlinks__path">{ &b.path }</span>
                                </a>
                            </li>
                        }
                    }) }
                </ul>
            }
        </section>
    }
}

#[derive(Properties, PartialEq)]
struct HistoryProps {
    id: String,
    locked: bool,
    on_restored: Callback<()>,
}

#[function_component(History)]
fn history(props: &HistoryProps) -> Html {
    let state = use_loaded(&props.id, 0, |id| async move {
        call(&ListDocumentVersions {
            document: DocumentRef::id(id),
        })
        .await
        .map(|out| out.versions)
    });
    let versions: &Vec<VersionRow> = match &*state {
        None => return html! {},
        Some(Err(e)) => return load_error(e),
        Some(Ok(versions)) => versions,
    };
    let locked = props.locked;
    html! {
        <section class="doc-view doc-view--versions">
            <p class="doc-view__hint">
                { "One version per save. Restoring adds a new version; history is never rewritten." }
            </p>
            if versions.is_empty() {
                <div class="doc-view__empty">
                    { "No versions yet. One is written a couple of seconds after each burst of edits." }
                </div>
            } else {
                <ol class="version-list">
                    { for versions.iter().map(|v| {
                        let restore = {
                            let (id, on_restored) = (v.id.clone(), props.on_restored.clone());
                            Callback::from(move |_: MouseEvent| {
                                let (id, on_restored) = (id.clone(), on_restored.clone());
                                spawn_local(async move {
                                    match call(&RestoreDocumentVersion { version_id: id }).await {
                                        Ok(_) => on_restored.emit(()),
                                        Err(e) => dom::toast("error", "Restore failed", &e),
                                    }
                                });
                            })
                        };
                        html! {
                            <li class="version-card">
                                <div class="version-card__row">
                                    <span class="version-card__seq">{ format!("v{}", v.seq) }</span>
                                    <span class="version-card__author" title={v.author.clone()}>{ &v.author }</span>
                                    <span class="version-card__meta">
                                        <span>{ short_time(&v.created_at) }</span>
                                        <span class="version-card__dot">{ "·" }</span>
                                        <span>{ format!("{} lines", v.line_count) }</span>
                                        if v.line_delta > 0 {
                                            <span class="version-card__delta version-card__delta--pos">
                                                { format!("+{}", v.line_delta) }
                                            </span>
                                        } else if v.line_delta < 0 {
                                            <span class="version-card__delta version-card__delta--neg">
                                                { v.line_delta }
                                            </span>
                                        }
                                    </span>
                                    <span class="version-card__restore">
                                        <button type="button" class="tag-action" onclick={restore}
                                                disabled={locked}
                                                title={if locked {
                                                    "Unlock the document to restore a version"
                                                } else {
                                                    "Restore this version as a new version"
                                                }}>
                                            { icon("rotate-ccw", "0.7") }
                                            <span>{ "Restore" }</span>
                                        </button>
                                    </span>
                                </div>
                            </li>
                        }
                    }) }
                </ol>
            }
        </section>
    }
}
