//! The workspace: the file tree and the open document as one app, mounted
//! at `/files`. The URL is the state ([`Route`]); everything is read and
//! written through `/rpc`, except live document sync (see `editor`).

mod dialog;
mod document;
mod dom;
mod editor;
mod tree;

use pack_api::documents::{DocumentRef, Mv};
use pack_api::workspace::tree::GetTree;
use pack_api::workspace::{GetTreeOutput, TreeRow};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;

use crate::islands::call;
use crate::model::{self, Route};
use dialog::{Dialog, DialogKind, Outcome};
use document::DocumentPane;
use dom::icon;
use editor::SaveStatus;
use tree::{Tree, TreeAction};

const COLLAPSE_KEY: &str = "tree-collapsed";

fn current_route() -> Route {
    let (pathname, search) = dom::location();
    Route::parse(&pathname, &search).unwrap_or_default()
}

fn load_collapsed() -> Vec<String> {
    dom::storage_get(COLLAPSE_KEY)
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

fn toggle_tree() {
    dom::set_tree_hidden(!dom::tree_hidden());
}

fn focus_tree() {
    if dom::tree_hidden() {
        dom::set_tree_hidden(false);
    }
    let row = dom::document()
        .query_selector(".tree-item--active, .tree-item[data-path]")
        .ok()
        .flatten()
        .and_then(|el| el.dyn_into::<web_sys::HtmlElement>().ok());
    if let Some(row) = row {
        let _ = row.focus();
    }
}

/// The row menu: where it is and what it is about (`None`: the empty area).
#[derive(Clone, PartialEq)]
struct Menu {
    x: i32,
    y: i32,
    row: Option<TreeRow>,
}

#[function_component(Workspace)]
pub fn workspace() -> Html {
    let route = use_state(current_route);
    let tree = use_state(|| Option::<GetTreeOutput>::None);
    // Bumped whenever the tree should be read again.
    let tree_epoch = use_state(|| 0u32);
    let collapsed = use_state(load_collapsed);
    let dialog = use_state(|| Option::<DialogKind>::None);
    let menu = use_state(|| Option::<Menu>::None);
    let tag_editing = use_state(|| Option::<String>::None);
    let status = use_state(SaveStatus::default);

    let navigate = {
        let route = route.clone();
        Callback::from(move |(next, replace): (Route, bool)| {
            if next == *route {
                return;
            }
            dom::push_url(&next.to_url(), replace);
            if next.path != route.path && next.path.is_some() && dom::is_narrow_screen() {
                // On a phone the tree covers the page: get out of the way.
                dom::set_tree_hidden(true);
            }
            route.set(next);
        })
    };

    // Page-level wiring, once: back/forward, the palette's navigation hook,
    // the header's tree toggle, shortcuts.
    {
        let route = route.clone();
        use_effect_with((), move |_| {
            let popstate = {
                let route = route.clone();
                dom::Listener::new(&dom::window(), "popstate", false, move |_| {
                    route.set(current_route())
                })
            };

            // `window.__packNavigate(url)`: open a workspace URL without a
            // page load. Returns false for URLs that are not the workspace's.
            let hook = Closure::<dyn Fn(String) -> bool>::new(move |url: String| {
                let (pathname, search) = url.split_once('?').unwrap_or((&url, ""));
                match Route::parse(pathname, search) {
                    Some(mut next) => {
                        // A bare filter (`/files?tags=…`) narrows the tree
                        // and leaves the open document where it is.
                        if next.path.is_none() && next.is_filtered() {
                            let here = current_route();
                            next.path = here.path;
                            next.view = here.view;
                        }
                        dom::push_url(&next.to_url(), false);
                        route.set(next);
                        true
                    }
                    None => false,
                }
            });
            let _ = js_sys::Reflect::set(&dom::window(), &"__packNavigate".into(), hook.as_ref());
            hook.forget();

            let toggle = dom::document()
                .get_element_by_id("tree-toggle")
                .map(|button| {
                    let _ = button.remove_attribute("hidden");
                    dom::Listener::new(&button, "click", false, |_| toggle_tree())
                });

            dom::register_key("mod+b", "Show or hide the file tree", toggle_tree);
            dom::register_key("mod+shift+e", "Focus the file tree", focus_tree);
            dom::register_key("mod+s", "Save the open document", editor::save_now);

            move || drop((popstate, toggle))
        });
    }

    // The tree follows the filter, and re-reads after every change.
    {
        let tree = tree.clone();
        use_effect_with(
            (route.tags.clone(), route.q.clone(), *tree_epoch),
            move |(tags, q, _)| {
                let input = GetTree {
                    tags: tags.clone(),
                    q: (!q.is_empty()).then(|| q.clone()),
                };
                spawn_local(async move {
                    match call(&input).await {
                        Ok(out) => tree.set(Some(out)),
                        Err(e) => dom::toast("error", "Could not load the file tree", &e),
                    }
                });
            },
        );
    }

    let refresh_tree = {
        let tree_epoch = tree_epoch.clone();
        Callback::from(move |_: ()| tree_epoch.set(*tree_epoch + 1))
    };

    let on_tree_action = {
        let (route, navigate, refresh_tree) =
            (route.clone(), navigate.clone(), refresh_tree.clone());
        let (collapsed, dialog, menu, tag_editing) = (
            collapsed.clone(),
            dialog.clone(),
            menu.clone(),
            tag_editing.clone(),
        );
        Callback::from(move |action: TreeAction| match action {
            TreeAction::Open(path) => navigate.emit((route.open(Some(&path)), false)),
            TreeAction::ToggleFolder(path) => {
                let mut next = (*collapsed).clone();
                model::toggle_collapsed(&mut next, &path);
                if let Ok(json) = serde_json::to_string(&next) {
                    dom::storage_set(COLLAPSE_KEY, &json);
                }
                collapsed.set(next);
            }
            TreeAction::Move(src, dst_parent) => {
                let Some(target) = model::move_target(&src, &dst_parent) else {
                    return;
                };
                let (route, navigate, refresh_tree) =
                    (route.clone(), navigate.clone(), refresh_tree.clone());
                spawn_local(async move {
                    let moved = call(&Mv {
                        document: DocumentRef::path(src.clone()),
                        new_path: target,
                    })
                    .await;
                    match moved {
                        Ok(entry) => {
                            refresh_tree.emit(());
                            let followed = route
                                .path
                                .as_deref()
                                .and_then(|open| model::follow_move(open, &src, &entry.path));
                            if let Some(path) = followed {
                                let mut next = (*route).clone();
                                next.path = Some(path);
                                navigate.emit((next, true));
                            }
                        }
                        Err(e) => dom::toast("error", "Move failed", &e),
                    }
                });
            }
            TreeAction::Menu(x, y, row) => menu.set(Some(Menu { x, y, row })),
            TreeAction::NewDocument => {
                let folder = route.path.as_deref().map(model::parent_of).unwrap_or("/");
                dialog.set(Some(DialogKind::NewDocument {
                    folder: folder.to_string(),
                }));
            }
            TreeAction::ClearFilter => navigate.emit((route.unfiltered(), false)),
            TreeAction::CloseTagEditor => {
                tag_editing.set(None);
                // The folder's tag dots may have changed.
                refresh_tree.emit(());
            }
        })
    };

    let on_dialog_done = {
        let (route, navigate, refresh_tree, dialog) = (
            route.clone(),
            navigate.clone(),
            refresh_tree.clone(),
            dialog.clone(),
        );
        Callback::from(move |outcome: Outcome| {
            dialog.set(None);
            let open = route.path.as_deref();
            match outcome {
                Outcome::Cancelled => return,
                Outcome::Created(path) => navigate.emit((route.open(Some(&path)), false)),
                Outcome::FolderCreated => {}
                Outcome::Moved { from, to } => {
                    if let Some(path) = open.and_then(|open| model::follow_move(open, &from, &to)) {
                        let mut next = (*route).clone();
                        next.path = Some(path);
                        navigate.emit((next, true));
                    }
                }
                Outcome::Removed(path) => {
                    if open.is_some_and(|open| open == path || model::is_under(open, &path)) {
                        navigate.emit((route.open(None), true));
                    }
                }
            }
            refresh_tree.emit(());
        })
    };

    let menu_view = (*menu).clone().map(|m| {
        let close = {
            let menu = menu.clone();
            Callback::from(move |_: ()| menu.set(None))
        };
        let pick = {
            let (menu, dialog, tag_editing) = (menu.clone(), dialog.clone(), tag_editing.clone());
            Callback::from(move |choice: MenuChoice| {
                menu.set(None);
                match choice {
                    MenuChoice::Dialog(kind) => dialog.set(Some(kind)),
                    MenuChoice::EditTags(path) => tag_editing.set(Some(path)),
                    MenuChoice::CopyPath(path) => {
                        let _ = dom::window().navigator().clipboard().write_text(&path);
                        dom::toast("success", "Path copied", &path);
                    }
                }
            })
        };
        html! { <RowMenu menu={m} {pick} {close} /> }
    });

    let header = dom::document()
        .get_element_by_id("header-left")
        .map(|host| create_portal(breadcrumb(&route, &navigate), host));
    let save_status = dom::document()
        .get_element_by_id("save-status")
        .map(|host| create_portal(html! { status.label() }, host));

    let on_new_document = on_tree_action.reform(|_: ()| TreeAction::NewDocument);
    let on_status = {
        let status = status.clone();
        Callback::from(move |next: SaveStatus| status.set(next))
    };

    html! {
        <div class="editor-layout">
            <Tree tree={(*tree).clone()} route={(*route).clone()}
                  collapsed={(*collapsed).clone()} tag_editing={(*tag_editing).clone()}
                  on_action={on_tree_action} />
            <div class="editor-main">
                <div class="editor-body">
                    <div class="editor-container">
                        <DocumentPane route={(*route).clone()} {navigate}
                                      on_tree_changed={refresh_tree} {on_status}
                                      {on_new_document} />
                    </div>
                </div>
            </div>
            { for menu_view }
            if let Some(kind) = (*dialog).clone() {
                <Dialog {kind} on_done={on_dialog_done} />
            }
            { for header }
            { for save_status }
        </div>
    }
}

/// `files / notes / idea.md` in the page header.
fn breadcrumb(route: &UseStateHandle<Route>, navigate: &Callback<(Route, bool)>) -> Html {
    let segments: Vec<&str> = route
        .path
        .as_deref()
        .map(|p| p.split('/').filter(|s| !s.is_empty()).collect())
        .unwrap_or_default();
    let root = route.open(None);
    let root_view = if segments.is_empty() {
        html! { <span class="app-header__crumb app-header__crumb--current">{ "files" }</span> }
    } else {
        let href = root.to_url();
        let navigate = navigate.clone();
        let onclick = Callback::from(move |e: MouseEvent| {
            if dom::is_plain_click(&e) {
                e.prevent_default();
                navigate.emit((root.clone(), false));
            }
        });
        html! { <a {href} {onclick} class="app-header__crumb">{ "files" }</a> }
    };
    let last = segments.len().saturating_sub(1);
    html! {
        <>
        { root_view }
        { for segments.iter().enumerate().map(|(i, segment)| html! {
            <>
            <span class="app-header__sep">{ "/" }</span>
            <span class={classes!(
                "app-header__crumb",
                (i == last).then_some("app-header__crumb--current"),
            )}>{ segment.to_string() }</span>
            </>
        }) }
        </>
    }
}

// ---------- row menu ----------

#[derive(Clone, PartialEq)]
enum MenuChoice {
    Dialog(DialogKind),
    EditTags(String),
    CopyPath(String),
}

#[derive(Properties, PartialEq)]
struct RowMenuProps {
    menu: Menu,
    pick: Callback<MenuChoice>,
    close: Callback<()>,
}

#[function_component(RowMenu)]
fn row_menu(props: &RowMenuProps) -> Html {
    let node = use_node_ref();
    {
        let (node, close) = (node.clone(), props.close.clone());
        use_effect_with((), move |_| {
            let outside = {
                let (node, close) = (node.clone(), close.clone());
                dom::Listener::new(&dom::document(), "mousedown", true, move |e| {
                    let inside = e
                        .target()
                        .and_then(|t| t.dyn_into::<web_sys::Node>().ok())
                        .zip(node.get())
                        .is_some_and(|(target, menu)| menu.contains(Some(&target)));
                    if !inside {
                        close.emit(());
                    }
                })
            };
            let escape = {
                let close = close.clone();
                dom::Listener::new(&dom::document(), "keydown", true, move |e| {
                    if e.dyn_ref::<web_sys::KeyboardEvent>()
                        .is_some_and(|k| k.key() == "Escape")
                    {
                        close.emit(());
                    }
                })
            };
            let scroll =
                dom::Listener::new(&dom::window(), "scroll", true, move |_| close.emit(()));
            move || drop((outside, escape, scroll))
        });
    }

    let item = |icon_name: &'static str, label: &'static str, choice: MenuChoice| {
        let pick = props.pick.clone();
        html! {
            <button type="button" class="ctx-menu__item"
                    onclick={Callback::from(move |_: MouseEvent| pick.emit(choice.clone()))}>
                { icon(icon_name, "0.7") }
                <span>{ label }</span>
            </button>
        }
    };
    let new_document = |folder: &str| {
        MenuChoice::Dialog(DialogKind::NewDocument {
            folder: folder.to_string(),
        })
    };
    let new_folder = |folder: &str| {
        MenuChoice::Dialog(DialogKind::NewFolder {
            folder: folder.to_string(),
        })
    };

    let new_skill = |folder: &str| {
        MenuChoice::Dialog(DialogKind::NewSkill {
            folder: folder.to_string(),
        })
    };

    let items = match &props.menu.row {
        None => html! {
            <>
            { item("file-plus", "New document", new_document("/")) }
            { item("file-plus", "New skill", new_skill("/")) }
            { item("folder-plus", "New folder", new_folder("/")) }
            </>
        },
        Some(row) => {
            let path = row.path.clone();
            html! {
                <>
                if row.is_folder {
                    { item("tag", "Edit tags", MenuChoice::EditTags(path.clone())) }
                    { item("file-plus", "New document inside", new_document(&path)) }
                    { item("file-plus", "New skill inside", new_skill(&path)) }
                    { item("folder-plus", "New folder inside", new_folder(&path)) }
                }
                { item("pencil", "Rename", MenuChoice::Dialog(DialogKind::Rename { path: path.clone() })) }
                { item("copy", "Copy path", MenuChoice::CopyPath(path.clone())) }
                { item("trash-2", "Delete", MenuChoice::Dialog(DialogKind::Delete {
                    path: path.clone(),
                    is_folder: row.is_folder,
                })) }
                </>
            }
        }
    };

    // Keep the menu on screen near the right and bottom edges.
    let width = dom::window()
        .inner_width()
        .ok()
        .and_then(|w| w.as_f64())
        .unwrap_or(1024.0) as i32;
    let height = dom::window()
        .inner_height()
        .ok()
        .and_then(|h| h.as_f64())
        .unwrap_or(768.0) as i32;
    let x = props.menu.x.min(width - 190).max(4);
    let y = props.menu.y.min(height - 230).max(4);
    html! {
        <div class="ctx-menu" ref={node} style={format!("left: {x}px; top: {y}px;")}>
            { items }
        </div>
    }
}
