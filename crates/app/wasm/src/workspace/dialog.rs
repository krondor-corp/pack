//! The workspace's modal dialogs: new document, new folder, rename, delete.
//! Each does its own request and reports what changed.

use pack_api::documents::{CreateDocument, DocumentRef, Mkdir, Mv, Rm};
use pack_api::skills;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;

use crate::islands::call;
use crate::model;

#[derive(Debug, Clone, PartialEq)]
pub enum DialogKind {
    /// A new document, offered inside `folder`.
    NewDocument {
        folder: String,
    },
    NewFolder {
        folder: String,
    },
    /// A new skill, offered inside `folder`.
    NewSkill {
        folder: String,
    },
    Rename {
        path: String,
    },
    Delete {
        path: String,
        is_folder: bool,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Cancelled,
    /// A document now exists at this path.
    Created(String),
    FolderCreated,
    Moved {
        from: String,
        to: String,
    },
    Removed(String),
}

/// What the path input starts with for something new inside `folder`.
fn prefill(folder: &str) -> String {
    if folder == "/" || folder.is_empty() {
        String::new()
    } else {
        format!("{}/", folder.trim_start_matches('/'))
    }
}

async fn run(kind: DialogKind, value: String, extra: String) -> Result<Outcome, String> {
    match kind {
        DialogKind::NewSkill { .. } => {
            let (path, name) = skills::place(&value)?;
            if extra.trim().chars().count() > skills::MAX_DESCRIPTION_CHARS {
                return Err(format!(
                    "At most {} characters",
                    skills::MAX_DESCRIPTION_CHARS
                ));
            }
            let created = call(&CreateDocument {
                path,
                content: Some(skills::template(&name, &extra)),
                tags: None,
            })
            .await?;
            Ok(Outcome::Created(created.path))
        }
        DialogKind::NewDocument { .. } => {
            let path = model::normalize_new_path(&value, "Document")?;
            let created = call(&CreateDocument {
                path,
                content: None,
                tags: None,
            })
            .await?;
            Ok(Outcome::Created(created.path))
        }
        DialogKind::NewFolder { .. } => {
            let path = model::normalize_new_path(&value, "Folder")?;
            call(&Mkdir { path }).await?;
            Ok(Outcome::FolderCreated)
        }
        DialogKind::Rename { path } => {
            let Some(target) = model::rename_target(&path, &value)? else {
                return Ok(Outcome::Cancelled);
            };
            let moved = call(&Mv {
                document: DocumentRef::path(path.clone()),
                new_path: target,
            })
            .await?;
            Ok(Outcome::Moved {
                from: path,
                to: moved.path,
            })
        }
        DialogKind::Delete { path, is_folder } => {
            call(&Rm {
                document: DocumentRef::path(path.clone()),
                recursive: is_folder,
            })
            .await?;
            Ok(Outcome::Removed(path))
        }
    }
}

#[derive(Properties, PartialEq)]
pub struct DialogProps {
    pub kind: DialogKind,
    pub on_done: Callback<Outcome>,
}

#[function_component(Dialog)]
pub fn dialog(props: &DialogProps) -> Html {
    let node = use_node_ref();
    let input = use_node_ref();
    // The second field, for the one dialog that has two.
    let extra = use_node_ref();
    let primary = use_node_ref();
    let error = use_state(|| Option::<String>::None);
    let busy = use_state(|| false);

    let placeholder = match &props.kind {
        DialogKind::NewSkill { .. } => "trip-note",
        DialogKind::Rename { .. } => "",
        _ => "folder/name.md",
    };
    let (title, label, initial, note, submit_label) = match &props.kind {
        DialogKind::NewSkill { folder } => {
            ("New skill", Some("Name"), prefill(folder), None, "Create")
        }
        DialogKind::NewDocument { folder } => (
            "New document",
            Some("Path"),
            prefill(folder),
            Some("Folders in the path are created automatically.".to_string()),
            "Create",
        ),
        DialogKind::NewFolder { folder } => {
            ("New folder", Some("Path"), prefill(folder), None, "Create")
        }
        DialogKind::Rename { path } => (
            "Rename",
            Some("Name"),
            model::name_of(path).to_string(),
            None,
            "Rename",
        ),
        DialogKind::Delete { path, is_folder } => (
            "Delete",
            None,
            String::new(),
            Some(if *is_folder {
                format!("Delete the folder {path} and everything inside it?")
            } else {
                format!("Delete {path}?")
            }),
            "Delete",
        ),
    };

    // A <dialog> only becomes modal through its own method.
    {
        let (node, input, primary) = (node.clone(), input.clone(), primary.clone());
        // The input starts with `initial` and is the user's from then on: a
        // `value` attribute would put it back on every render, wiping what
        // they typed when a refusal is shown.
        let initial = initial.clone();
        use_effect_with((), move |_| {
            if let Some(dialog) = node.cast::<web_sys::HtmlDialogElement>() {
                let _ = dialog.show_modal();
            }
            if let Some(input) = input.cast::<web_sys::HtmlInputElement>() {
                input.set_value(&initial);
                let _ = input.focus();
                let end = input.value().len() as u32;
                let _ = input.set_selection_range(end, end);
            } else if let Some(button) = primary.cast::<web_sys::HtmlElement>() {
                // Nothing to type: Enter confirms, as it would in an alert.
                let _ = button.focus();
            }
        });
    }

    let submit = {
        let (kind, on_done, input) = (props.kind.clone(), props.on_done.clone(), input.clone());
        let extra = extra.clone();
        let (error, busy) = (error.clone(), busy.clone());
        Callback::from(move |_: ()| {
            if *busy {
                return;
            }
            let value = input
                .cast::<web_sys::HtmlInputElement>()
                .map(|i| i.value())
                .unwrap_or_default();
            let extra_value = extra
                .cast::<web_sys::HtmlTextAreaElement>()
                .map(|t| t.value())
                .unwrap_or_default();
            busy.set(true);
            let (kind, on_done, error, busy) =
                (kind.clone(), on_done.clone(), error.clone(), busy.clone());
            spawn_local(async move {
                match run(kind, value, extra_value).await {
                    Ok(outcome) => on_done.emit(outcome),
                    Err(message) => {
                        error.set(Some(message));
                        busy.set(false);
                    }
                }
            });
        })
    };
    let cancel = props.on_done.reform(|_: MouseEvent| Outcome::Cancelled);
    // Escape closes a modal dialog natively; report it as a cancel.
    let on_native_cancel = props.on_done.reform(|_: Event| Outcome::Cancelled);
    let onsubmit = {
        let submit = submit.clone();
        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            submit.emit(());
        })
    };
    let on_backdrop = {
        let on_done = props.on_done.clone();
        Callback::from(move |e: MouseEvent| {
            // A click on the backdrop lands on the <dialog> itself.
            let on_dialog = e
                .target()
                .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
                .is_some_and(|el| el.tag_name().eq_ignore_ascii_case("dialog"));
            if on_dialog {
                on_done.emit(Outcome::Cancelled);
            }
        })
    };

    html! {
        <dialog class="dialog" ref={node} oncancel={on_native_cancel} onclick={on_backdrop}>
            <form class="dialog__form" {onsubmit}>
                <h2 class="dialog__title">{ title }</h2>
                if let Some(label) = label {
                    <label class="dialog__label" for="workspace-dialog-input">{ label }</label>
                    <input id="workspace-dialog-input" class="dialog__input" type="text"
                           autocomplete="off" ref={input}
                           {placeholder} />
                }
                if matches!(props.kind, DialogKind::NewSkill { .. }) {
                    <label class="dialog__label" for="workspace-dialog-extra">{ "Description" }</label>
                    <textarea id="workspace-dialog-extra" class="dialog__input dialog__textarea"
                              rows="3" ref={extra}
                              placeholder="What it does, and when to use it"></textarea>
                }
                if let Some(note) = note {
                    <p class="dialog__note">{ note }</p>
                }
                if let Some(message) = &*error {
                    <p class="dialog__error">{ message }</p>
                }
                <div class="dialog__actions">
                    <button type="button" class="dialog__btn" onclick={cancel}>{ "Cancel" }</button>
                    <button type="submit" class="dialog__btn dialog__btn--primary" disabled={*busy}
                            ref={primary}>
                        { submit_label }
                    </button>
                </div>
            </form>
        </dialog>
    }
}
