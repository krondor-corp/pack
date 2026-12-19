//! The file tree: rows, collapse, drag-to-move, the row menu and the
//! in-place folder tag editor. The parent owns the data and the dialogs;
//! this draws rows and reports what the user asked for.

use pack_api::skills;
use pack_api::workspace::{GetTreeOutput, TreeRow};
use wasm_bindgen::JsCast;
use yew::prelude::*;

use super::dom::{self, icon, icon_class};
use crate::islands::TagEditor;
use crate::model::{self, Route};

/// What the user asked the tree to do.
#[derive(Debug, Clone, PartialEq)]
pub enum TreeAction {
    Open(String),
    ToggleFolder(String),
    /// Move the first path into the folder named by the second.
    Move(String, String),
    /// Open the row menu at a screen position; `None` for the empty area.
    Menu(i32, i32, Option<TreeRow>),
    NewDocument,
    ClearFilter,
    CloseTagEditor,
}

#[derive(Properties, PartialEq)]
pub struct TreeProps {
    /// `None` until the first load.
    pub tree: Option<GetTreeOutput>,
    pub route: Route,
    pub collapsed: Vec<String>,
    /// The folder whose tags are being edited in place.
    pub tag_editing: Option<String>,
    pub on_action: Callback<TreeAction>,
}

fn row_of(target: Option<web_sys::EventTarget>) -> Option<web_sys::HtmlElement> {
    target?
        .dyn_into::<web_sys::Element>()
        .ok()?
        .closest(".tree-item[data-path]")
        .ok()??
        .dyn_into()
        .ok()
}

/// The rows a keyboard user can move between, in order.
fn focusable_rows(list: &web_sys::Element) -> Vec<web_sys::HtmlElement> {
    let Ok(nodes) = list.query_selector_all(".tree-item[data-path]") else {
        return Vec::new();
    };
    (0..nodes.length())
        .filter_map(|i| nodes.item(i)?.dyn_into().ok())
        .collect()
}

#[function_component(Tree)]
pub fn tree(props: &TreeProps) -> Html {
    let list = use_node_ref();
    let dragging = use_state(|| Option::<String>::None);
    // `Some("/")` is the list itself: a drop into the root.
    let drop_target = use_state(|| Option::<String>::None);

    let filtered = props.route.is_filtered();
    let active = props.route.path.as_deref();
    let act = props.on_action.clone();

    // Arrow keys walk the rows; Enter opens; left/right fold a folder.
    let on_keydown = {
        let list = list.clone();
        Callback::from(move |e: KeyboardEvent| {
            let Some(row) = row_of(e.target()) else {
                return;
            };
            let Some(list) = list.cast::<web_sys::Element>() else {
                return;
            };
            let rows = focusable_rows(&list);
            let Some(i) = rows.iter().position(|r| r == &row) else {
                return;
            };
            let is_folder = row.get_attribute("data-kind").as_deref() == Some("folder");
            let collapsed = row.class_list().contains("tree-item--collapsed");
            match e.key().as_str() {
                "ArrowDown" => {
                    e.prevent_default();
                    if let Some(next) = rows.get(i + 1) {
                        let _ = next.focus();
                    }
                }
                "ArrowUp" => {
                    e.prevent_default();
                    if let Some(prev) = i.checked_sub(1).and_then(|j| rows.get(j)) {
                        let _ = prev.focus();
                    }
                }
                "Enter" => {
                    e.prevent_default();
                    row.click();
                }
                "ArrowRight" if is_folder && collapsed => {
                    e.prevent_default();
                    row.click();
                }
                "ArrowLeft" if is_folder && !collapsed => {
                    e.prevent_default();
                    row.click();
                }
                "Escape" => {
                    e.prevent_default();
                    let _ = row.blur();
                }
                _ => {}
            }
        })
    };

    let on_context = {
        let act = act.clone();
        let rows = props
            .tree
            .as_ref()
            .map(|t| t.rows.clone())
            .unwrap_or_default();
        Callback::from(move |e: MouseEvent| {
            e.prevent_default();
            let row = row_of(e.target())
                .and_then(|el| el.get_attribute("data-path"))
                .and_then(|path| rows.iter().find(|r| r.path == path).cloned());
            act.emit(TreeAction::Menu(e.client_x(), e.client_y(), row));
        })
    };

    // Dropping on a folder moves into it; anywhere else, into the root.
    let on_dragover = {
        let (dragging, drop_target) = (dragging.clone(), drop_target.clone());
        Callback::from(move |e: DragEvent| {
            if dragging.is_none() {
                return;
            }
            e.prevent_default();
            let folder = row_of(e.target())
                .filter(|el| el.get_attribute("data-kind").as_deref() == Some("folder"))
                .and_then(|el| el.get_attribute("data-path"))
                .filter(|path| Some(path) != dragging.as_ref());
            let next = Some(folder.unwrap_or_else(|| "/".to_string()));
            if *drop_target != next {
                drop_target.set(next);
            }
        })
    };
    let on_drop = {
        let (dragging, drop_target, act) = (dragging.clone(), drop_target.clone(), act.clone());
        Callback::from(move |e: DragEvent| {
            e.prevent_default();
            if let (Some(src), Some(dst)) = ((*dragging).clone(), (*drop_target).clone()) {
                if model::move_target(&src, &dst).is_some() {
                    act.emit(TreeAction::Move(src, dst));
                }
            }
            dragging.set(None);
            drop_target.set(None);
        })
    };
    let on_dragend = {
        let (dragging, drop_target) = (dragging.clone(), drop_target.clone());
        Callback::from(move |_: DragEvent| {
            dragging.set(None);
            drop_target.set(None);
        })
    };
    let on_dragstart = {
        let dragging = dragging.clone();
        Callback::from(move |e: DragEvent| {
            let Some(path) = row_of(e.target()).and_then(|el| el.get_attribute("data-path")) else {
                return;
            };
            if let Some(data) = e.data_transfer() {
                data.set_effect_allowed("move");
                let _ = data.set_data("text/plain", &path);
            }
            dragging.set(Some(path));
        })
    };

    let rows: Html = match &props.tree {
        None => html! {},
        Some(tree) => tree
            .rows
            .iter()
            // A filtered tree is already pruned to what matches: show all of it.
            .filter(|row| filtered || !model::is_hidden(&row.path, &props.collapsed, active))
            .map(|row| {
                let style = format!("padding-left: {}px;", 8 + row.depth * 14);
                let is_drop = drop_target.as_deref() == Some(row.path.as_str());
                let is_dragged = dragging.as_deref() == Some(row.path.as_str());
                if row.is_folder {
                    let collapsed =
                        !filtered && model::shows_collapsed(&row.path, &props.collapsed, active);
                    let onclick = {
                        let (act, path) = (act.clone(), row.path.clone());
                        Callback::from(move |_: MouseEvent| {
                            act.emit(TreeAction::ToggleFolder(path.clone()))
                        })
                    };
                    let editing = props.tag_editing.as_deref() == Some(row.path.as_str());
                    let tags_csv = row
                        .tags
                        .iter()
                        .map(|t| t.name.as_str())
                        .collect::<Vec<_>>()
                        .join(",");
                    html! {
                        <>
                        <div key={row.path.clone()}
                             class={classes!(
                                 "tree-item", "tree-item--folder",
                                 collapsed.then_some("tree-item--collapsed"),
                                 is_drop.then_some("tree-item--drop-target"),
                                 is_dragged.then_some("tree-item--dragging"),
                             )}
                             draggable="true" tabindex="-1"
                             data-path={row.path.clone()} data-kind="folder"
                             {style} {onclick}>
                            <button type="button" class="tree-item__chev" tabindex="-1"
                                    aria-label={if collapsed { "Expand folder" } else { "Collapse folder" }}>
                                { icon("chevron-down", "0.55") }
                            </button>
                            { icon_class("folder", "0.6", "tree-item__icon") }
                            <span class="tree-item__name">{ &row.name }</span>
                            <span class="tree-item__dots">
                                { for row.tags.iter().map(|t| html! {
                                    <span class="tree-item__dot" title={t.name.clone()}
                                          style={format!("background: {}", t.color)}></span>
                                }) }
                            </span>
                        </div>
                        if editing {
                            <TagPopover path={row.path.clone()} tags={tags_csv}
                                        on_close={act.reform(|_| TreeAction::CloseTagEditor)} />
                        }
                        </>
                    }
                } else {
                    let is_active = active == Some(row.path.as_str());
                    let href = props.route.open(Some(&row.path)).to_url();
                    let onclick = {
                        let (act, path) = (act.clone(), row.path.clone());
                        Callback::from(move |e: MouseEvent| {
                            if dom::is_plain_click(&e) {
                                e.prevent_default();
                                act.emit(TreeAction::Open(path.clone()));
                            }
                        })
                    };
                    html! {
                        <a key={row.path.clone()} {href}
                           class={classes!(
                               "tree-item", "tree-item--file",
                               is_active.then_some("tree-item--active"),
                               is_dragged.then_some("tree-item--dragging"),
                           )}
                           draggable="true" tabindex="-1"
                           data-path={row.path.clone()} data-kind="file"
                           {style} {onclick}>
                            // A skill has its own icon, and shows its name
                            // without the extension that makes it one.
                            if let Some(stem) = skills::file_stem(&row.path) {
                                { icon_class("zap", "0.6", "tree-item__icon") }
                                <span class="tree-item__name">{ stem }</span>
                            } else {
                                { icon_class("file-text", "0.6", "tree-item__icon") }
                                <span class="tree-item__name">{ &row.name }</span>
                            }
                        </a>
                    }
                }
            })
            .collect(),
    };

    let is_empty = props.tree.as_ref().is_some_and(|t| t.rows.is_empty());
    let filter_chips = props
        .tree
        .as_ref()
        .map(|t| t.filter_tags.clone())
        .unwrap_or_default();
    let clear_href = props.route.unfiltered().to_url();
    let on_clear = {
        let act = act.clone();
        Callback::from(move |e: MouseEvent| {
            if dom::is_plain_click(&e) {
                e.prevent_default();
                act.emit(TreeAction::ClearFilter);
            }
        })
    };

    html! {
        <aside id="tree-pane" class="tree-pane">
            if filtered {
                <div class="tree-filter">
                    if !props.route.q.is_empty() {
                        <span class="filter-chip filter-chip--q" title="Matching this search">
                            { icon("search", "0.55") }
                            <span class="filter-chip__label">{ &props.route.q }</span>
                        </span>
                    }
                    { for filter_chips.iter().map(|chip| html! {
                        <span class="filter-chip" title="Carrying this tag">
                            <span class="tag-chip__dot" style={format!("background: {}", chip.color)}></span>
                            <span class="filter-chip__label">{ &chip.name }</span>
                        </span>
                    }) }
                    <a href={clear_href} onclick={on_clear} class="tree-filter__clear"
                       aria-label="Clear filter" title="Clear filter">{ "×" }</a>
                </div>
                if is_empty {
                    <p class="tree-filter__empty">{ "No files match this filter." }</p>
                }
            }
            <nav id="tree-list" ref={list}
                 class={classes!(
                     "tree-pane__list",
                     (drop_target.as_deref() == Some("/")).then_some("tree-pane__list--drop-target"),
                 )}
                 onkeydown={on_keydown} oncontextmenu={on_context}
                 ondragstart={on_dragstart} ondragover={on_dragover}
                 ondrop={on_drop} ondragend={on_dragend}>
                { rows }
            </nav>
            <button id="new-file-btn" type="button" class="tree-pane__new"
                    aria-label="New document"
                    title="New document — folders in the path are created automatically"
                    onclick={act.reform(|_| TreeAction::NewDocument)}>
                { icon("plus", "0.75") }
                <span>{ "New document" }</span>
            </button>
        </aside>
    }
}

#[derive(Properties, PartialEq)]
struct TagPopoverProps {
    path: String,
    tags: String,
    on_close: Callback<()>,
}

/// The tag editor for one folder, shown under its row until the user clicks
/// elsewhere or presses Escape.
#[function_component(TagPopover)]
fn tag_popover(props: &TagPopoverProps) -> Html {
    let node = use_node_ref();
    {
        let (node, on_close) = (node.clone(), props.on_close.clone());
        use_effect_with((), move |_| {
            if let Some(input) = node
                .cast::<web_sys::Element>()
                .and_then(|el| el.query_selector("input").ok().flatten())
                .and_then(|el| el.dyn_into::<web_sys::HtmlElement>().ok())
            {
                let _ = input.focus();
            }
            let outside = {
                let (node, on_close) = (node.clone(), on_close.clone());
                dom::Listener::new(&dom::document(), "mousedown", true, move |e| {
                    let inside = e
                        .target()
                        .and_then(|t| t.dyn_into::<web_sys::Node>().ok())
                        .zip(node.get())
                        .is_some_and(|(target, popover)| popover.contains(Some(&target)));
                    if !inside {
                        on_close.emit(());
                    }
                })
            };
            let escape = dom::Listener::new(&dom::document(), "keydown", true, move |e| {
                if e.dyn_ref::<web_sys::KeyboardEvent>()
                    .is_some_and(|k| k.key() == "Escape")
                {
                    on_close.emit(());
                }
            });
            move || drop((outside, escape))
        });
    }
    html! {
        <div class="tree-tag-popover" ref={node}>
            <TagEditor path={props.path.clone()} tags={props.tags.clone()} inherited={String::new()} />
            <div class="tree-tag-popover__hint">{ "Inherited by everything inside this folder" }</div>
        </div>
    }
}
