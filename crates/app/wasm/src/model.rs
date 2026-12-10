//! The workspace's decisions, free of the DOM so they test natively: what a
//! URL means, which tree rows show, where a move lands, and when an edit is
//! sent. The Yew components in `workspace` hold the state and do the I/O.

/// Which face of a document is showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum View {
    #[default]
    Edit,
    Chunks,
    Backlinks,
    History,
}

impl View {
    fn as_query(self) -> Option<&'static str> {
        match self {
            View::Edit => None,
            View::Chunks => Some("chunks"),
            View::Backlinks => Some("backlinks"),
            View::History => Some("history"),
        }
    }

    fn from_query(raw: &str) -> Self {
        match raw {
            "chunks" => View::Chunks,
            "backlinks" => View::Backlinks,
            "history" => View::History,
            _ => View::Edit,
        }
    }
}

/// Everything the address bar says about the workspace:
/// `/files/<path>?view=…&tags=a,b&q=…`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Route {
    /// The open document's path, `None` at `/files`.
    pub path: Option<String>,
    pub view: View,
    /// The tree's tag filter.
    pub tags: Vec<String>,
    /// The tree's search filter.
    pub q: String,
}

impl Route {
    /// Read a location. `pathname` is percent-encoded as the browser gives
    /// it; `search` may carry its leading `?`. `None` when the pathname is
    /// not the workspace's.
    pub fn parse(pathname: &str, search: &str) -> Option<Self> {
        let rest = pathname.strip_prefix("/files")?;
        if !(rest.is_empty() || rest.starts_with('/')) {
            return None;
        }
        let decoded = percent_decode(rest);
        let trimmed = decoded.trim_end_matches('/');
        let path = (!trimmed.is_empty()).then(|| trimmed.to_string());

        let mut route = Route {
            path,
            ..Route::default()
        };
        for pair in search.trim_start_matches('?').split('&') {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            let value = percent_decode(&value.replace('+', " "));
            match key {
                "view" => route.view = View::from_query(&value),
                "tags" => {
                    route.tags = value
                        .split(',')
                        .map(str::trim)
                        .filter(|t| !t.is_empty())
                        .map(str::to_string)
                        .collect()
                }
                "q" => route.q = value.trim().to_string(),
                _ => {}
            }
        }
        if route.path.is_none() {
            route.view = View::Edit;
        }
        Some(route)
    }

    /// The URL for this route.
    pub fn to_url(&self) -> String {
        let mut url = String::from("/files");
        if let Some(path) = &self.path {
            for segment in path.split('/').filter(|s| !s.is_empty()) {
                url.push('/');
                url.push_str(&percent_encode(segment));
            }
        }
        let mut query: Vec<String> = Vec::new();
        if let (Some(_), Some(view)) = (&self.path, self.view.as_query()) {
            query.push(format!("view={view}"));
        }
        if !self.tags.is_empty() {
            let tags: Vec<String> = self.tags.iter().map(|t| percent_encode(t)).collect();
            query.push(format!("tags={}", tags.join(",")));
        }
        if !self.q.is_empty() {
            query.push(format!("q={}", percent_encode(&self.q)));
        }
        if !query.is_empty() {
            url.push('?');
            url.push_str(&query.join("&"));
        }
        url
    }

    /// This route showing another document (or none), keeping the filter.
    pub fn open(&self, path: Option<&str>) -> Self {
        Route {
            path: path.map(str::to_string),
            view: View::Edit,
            tags: self.tags.clone(),
            q: self.q.clone(),
        }
    }

    /// This route showing another face of the same document.
    pub fn with_view(&self, view: View) -> Self {
        Route {
            view,
            ..self.clone()
        }
    }

    /// This route with the tree filter dropped.
    pub fn unfiltered(&self) -> Self {
        Route {
            tags: Vec::new(),
            q: String::new(),
            ..self.clone()
        }
    }

    pub fn is_filtered(&self) -> bool {
        !self.tags.is_empty() || !self.q.is_empty()
    }
}

fn percent_encode(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for byte in raw.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn percent_decode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = (bytes[i] == b'%')
            .then(|| raw.get(i + 1..i + 3))
            .flatten()
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match hex {
            Some(byte) => {
                out.push(byte);
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

// ---------- paths ----------

/// The last segment of a path.
pub fn name_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// The folder holding `path`: `/` for a top-level entry.
pub fn parent_of(path: &str) -> &str {
    match path.rfind('/') {
        Some(0) | None => "/",
        Some(i) => &path[..i],
    }
}

pub fn join(parent: &str, name: &str) -> String {
    if parent == "/" || parent.is_empty() {
        format!("/{name}")
    } else {
        format!("{parent}/{name}")
    }
}

/// Is `path` inside the folder `ancestor` (at any depth)?
pub fn is_under(path: &str, ancestor: &str) -> bool {
    path.strip_prefix(ancestor)
        .is_some_and(|rest| rest.starts_with('/'))
}

/// What a dialog's path input means: absolute, no trailing slash. `Err`
/// carries the message to show.
pub fn normalize_new_path(raw: &str, what: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "/" {
        return Err(format!("{what} needs a name"));
    }
    if trimmed.ends_with('/') {
        return Err(format!("{what} needs a name after the last /"));
    }
    Ok(if trimmed.starts_with('/') {
        trimmed.to_string()
    } else {
        format!("/{trimmed}")
    })
}

/// Where a rename lands, or why the new name is refused. `Ok(None)` when
/// the name did not change.
pub fn rename_target(path: &str, new_name: &str) -> Result<Option<String>, String> {
    let name = new_name.trim();
    if name.is_empty() {
        return Err("Name is required".to_string());
    }
    if name.contains('/') {
        return Err("Name cannot contain /".to_string());
    }
    if name == name_of(path) {
        return Ok(None);
    }
    Ok(Some(join(parent_of(path), name)))
}

/// Where dropping `src` onto the folder `dst_parent` lands. `None` when the
/// drop changes nothing or would put a folder inside itself.
pub fn move_target(src: &str, dst_parent: &str) -> Option<String> {
    let dst = join(dst_parent, name_of(src));
    if dst == src || dst_parent == src || is_under(dst_parent, src) {
        return None;
    }
    Some(dst)
}

/// What an open document's path becomes when `from` (it, or a folder above
/// it) moves to `to`. `None` when the move does not touch it.
pub fn follow_move(open: &str, from: &str, to: &str) -> Option<String> {
    if open == from {
        Some(to.to_string())
    } else if is_under(open, from) {
        Some(format!("{to}{}", &open[from.len()..]))
    } else {
        None
    }
}

// ---------- tree ----------

/// Is this row hidden by a collapsed folder above it? A folder holding the
/// open document counts as expanded, so the open document always shows.
pub fn is_hidden(path: &str, collapsed: &[String], active: Option<&str>) -> bool {
    collapsed
        .iter()
        .filter(|c| !active.is_some_and(|a| is_under(a, c)))
        .any(|c| is_under(path, c))
}

/// Does this folder row show as collapsed?
pub fn shows_collapsed(path: &str, collapsed: &[String], active: Option<&str>) -> bool {
    collapsed.iter().any(|c| c == path) && !active.is_some_and(|a| is_under(a, path))
}

/// Flip a folder's collapsed state.
pub fn toggle_collapsed(collapsed: &mut Vec<String>, path: &str) {
    match collapsed.iter().position(|c| c == path) {
        Some(i) => {
            collapsed.remove(i);
        }
        None => collapsed.push(path.to_string()),
    }
}

// ---------- saving ----------

/// Tracks what the server has against what the editor holds, so that at
/// most one save is in flight, typing during a save is sent by the next
/// one, and a failed save is retried instead of forgotten.
#[derive(Debug, Default)]
pub struct Saver {
    /// The text the server last acknowledged.
    saved: String,
    /// Newer text not yet handed to a save.
    draft: Option<String>,
    /// The text a save is carrying right now.
    in_flight: Option<String>,
}

impl Saver {
    /// Start from the text the editor shows right after it mounts. Milkdown
    /// re-serializes what it loads, so this, not the stored text, is the
    /// baseline: opening a document is not an edit.
    pub fn new(baseline: String) -> Self {
        Saver {
            saved: baseline,
            draft: None,
            in_flight: None,
        }
    }

    /// The editor now holds `text`. Returns whether anything is unsaved.
    pub fn edit(&mut self, text: String) -> bool {
        let current = self.in_flight.as_ref().unwrap_or(&self.saved);
        self.draft = (*current != text).then_some(text);
        self.is_dirty()
    }

    /// The text to send, if there is unsaved text and no save in flight.
    pub fn start(&mut self) -> Option<String> {
        if self.in_flight.is_some() {
            return None;
        }
        let text = self.draft.take()?;
        self.in_flight = Some(text.clone());
        Some(text)
    }

    /// The save finished. On failure its text goes back to being unsaved,
    /// unless newer text has already replaced it.
    pub fn finish(&mut self, ok: bool) {
        let Some(text) = self.in_flight.take() else {
            return;
        };
        if ok {
            self.saved = text;
            if self.draft.as_ref() == Some(&self.saved) {
                self.draft = None;
            }
        } else if self.draft.is_none() {
            self.draft = Some(text);
        }
    }

    /// The server's text changed underneath (another editor, an agent).
    /// Unsent typing is dropped: the editor is about to show `text`.
    pub fn replaced(&mut self, text: String) {
        self.saved = text;
        self.draft = None;
    }

    /// Does the editor already show `text`? True for our own save coming
    /// back from the server, so it is not mistaken for a remote change.
    pub fn shows(&self, text: &str) -> bool {
        self.saved == text
            || self.in_flight.as_deref() == Some(text)
            || self.draft.as_deref() == Some(text)
    }

    pub fn is_dirty(&self) -> bool {
        self.draft.is_some() || self.in_flight.is_some()
    }

    pub fn is_saving(&self) -> bool {
        self.in_flight.is_some()
    }

    /// The newest text the editor is known to hold.
    pub fn latest(&self) -> &str {
        self.draft
            .as_ref()
            .or(self.in_flight.as_ref())
            .unwrap_or(&self.saved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collapsed(paths: &[&str]) -> Vec<String> {
        paths.iter().map(|p| p.to_string()).collect()
    }

    #[test]
    fn a_document_url_round_trips_with_its_view_and_filter() {
        let route = Route::parse(
            "/files/notes/my%20idea.md",
            "?view=history&tags=work,deep%20dive&q=sync+loop",
        )
        .unwrap();
        assert_eq!(route.path.as_deref(), Some("/notes/my idea.md"));
        assert_eq!(route.view, View::History);
        assert_eq!(route.tags, ["work", "deep dive"]);
        assert_eq!(route.q, "sync loop");
        let (pathname, search) = route
            .to_url()
            .split_once('?')
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .unwrap();
        assert_eq!(Route::parse(&pathname, &search).unwrap(), route);
    }

    #[test]
    fn the_root_has_no_document_and_no_view() {
        for pathname in ["/files", "/files/"] {
            let route = Route::parse(pathname, "?view=chunks").unwrap();
            assert_eq!(route.path, None);
            assert_eq!(route.view, View::Edit);
            assert_eq!(route.to_url(), "/files");
        }
    }

    #[test]
    fn other_pages_are_not_the_workspace() {
        assert_eq!(Route::parse("/settings", ""), None);
        assert_eq!(Route::parse("/filesystem", ""), None);
    }

    #[test]
    fn opening_another_document_keeps_the_filter_but_resets_the_view() {
        let route = Route::parse("/files/a.md", "?view=chunks&tags=work").unwrap();
        let next = route.open(Some("/b.md"));
        assert_eq!(next.to_url(), "/files/b.md?tags=work");
        assert_eq!(next.unfiltered().to_url(), "/files/b.md");
    }

    #[test]
    fn path_helpers_handle_the_root() {
        assert_eq!(name_of("/a/b.md"), "b.md");
        assert_eq!(parent_of("/a/b.md"), "/a");
        assert_eq!(parent_of("/b.md"), "/");
        assert_eq!(join("/", "b.md"), "/b.md");
        assert_eq!(join("/a", "b.md"), "/a/b.md");
        assert!(is_under("/a/b.md", "/a"));
        assert!(!is_under("/ab/c.md", "/a"));
        assert!(!is_under("/a", "/a"));
    }

    #[test]
    fn a_new_path_is_made_absolute_and_must_name_something() {
        assert_eq!(
            normalize_new_path(" notes/x.md ", "Document").unwrap(),
            "/notes/x.md"
        );
        assert!(normalize_new_path("/", "Document").is_err());
        assert!(normalize_new_path("/notes/", "Document").is_err());
    }

    #[test]
    fn a_rename_stays_in_its_folder_and_refuses_slashes() {
        assert_eq!(
            rename_target("/a/b.md", "c.md").unwrap().as_deref(),
            Some("/a/c.md")
        );
        assert_eq!(
            rename_target("/b.md", "c.md").unwrap().as_deref(),
            Some("/c.md")
        );
        assert_eq!(rename_target("/a/b.md", " b.md ").unwrap(), None);
        assert!(rename_target("/a/b.md", "x/y").is_err());
        assert!(rename_target("/a/b.md", "  ").is_err());
    }

    #[test]
    fn a_folder_cannot_be_dropped_into_itself_or_where_it_already_is() {
        assert_eq!(move_target("/a/b.md", "/c").as_deref(), Some("/c/b.md"));
        assert_eq!(move_target("/a/b.md", "/").as_deref(), Some("/b.md"));
        assert_eq!(move_target("/a/b.md", "/a"), None);
        assert_eq!(move_target("/a", "/a"), None);
        assert_eq!(move_target("/a", "/a/inner"), None);
    }

    #[test]
    fn the_open_document_follows_a_move_of_itself_or_a_folder_above() {
        assert_eq!(
            follow_move("/a/b.md", "/a/b.md", "/a/c.md").as_deref(),
            Some("/a/c.md")
        );
        assert_eq!(
            follow_move("/a/x/b.md", "/a", "/z").as_deref(),
            Some("/z/x/b.md")
        );
        assert_eq!(follow_move("/ab/b.md", "/a", "/z"), None);
    }

    #[test]
    fn a_collapsed_folder_hides_its_contents_unless_the_open_document_is_inside() {
        let closed = collapsed(&["/a"]);
        assert!(is_hidden("/a/b.md", &closed, None));
        assert!(is_hidden("/a/deep/c.md", &closed, Some("/other.md")));
        assert!(!is_hidden("/a", &closed, None));
        assert!(!is_hidden("/a/b.md", &closed, Some("/a/b.md")));
        assert!(shows_collapsed("/a", &closed, None));
        assert!(!shows_collapsed("/a", &closed, Some("/a/b.md")));
    }

    #[test]
    fn toggling_a_folder_twice_restores_it() {
        let mut closed = collapsed(&["/a"]);
        toggle_collapsed(&mut closed, "/b");
        assert_eq!(closed, ["/a", "/b"]);
        toggle_collapsed(&mut closed, "/a");
        assert_eq!(closed, ["/b"]);
    }

    #[test]
    fn opening_a_document_is_not_an_edit() {
        let mut saver = Saver::new("text".to_string());
        assert!(!saver.edit("text".to_string()));
        assert_eq!(saver.start(), None);
    }

    #[test]
    fn typing_during_a_save_is_sent_by_the_next_one() {
        let mut saver = Saver::new("a".to_string());
        assert!(saver.edit("ab".to_string()));
        assert_eq!(saver.start().as_deref(), Some("ab"));
        saver.edit("abc".to_string());
        assert_eq!(saver.start(), None, "one save at a time");
        saver.finish(true);
        assert!(saver.is_dirty());
        assert_eq!(saver.start().as_deref(), Some("abc"));
        saver.finish(true);
        assert!(!saver.is_dirty());
    }

    #[test]
    fn typing_back_to_what_is_being_saved_leaves_nothing_to_send() {
        let mut saver = Saver::new("a".to_string());
        saver.edit("ab".to_string());
        saver.start();
        saver.edit("abc".to_string());
        saver.edit("ab".to_string());
        saver.finish(true);
        assert!(!saver.is_dirty());
    }

    #[test]
    fn a_failed_save_is_retried_with_the_newest_text() {
        let mut saver = Saver::new("a".to_string());
        saver.edit("ab".to_string());
        saver.start();
        saver.finish(false);
        assert_eq!(
            saver.start().as_deref(),
            Some("ab"),
            "the failed text is still unsaved"
        );

        saver.edit("abc".to_string());
        saver.finish(false);
        assert_eq!(
            saver.start().as_deref(),
            Some("abc"),
            "newer typing wins over the failed text"
        );
    }

    #[test]
    fn our_own_save_coming_back_is_not_a_remote_change() {
        let mut saver = Saver::new("a".to_string());
        saver.edit("ab".to_string());
        saver.start();
        saver.edit("abc".to_string());
        assert!(saver.shows("ab"), "the save in flight");
        saver.finish(true);
        assert!(
            saver.shows("ab"),
            "the acknowledged save, with newer typing pending"
        );
        assert!(!saver.shows("someone else's text"));
    }

    #[test]
    fn a_remote_change_becomes_the_baseline() {
        let mut saver = Saver::new("a".to_string());
        saver.edit("ab".to_string());
        saver.replaced("remote".to_string());
        assert!(!saver.is_dirty());
        assert_eq!(saver.latest(), "remote");
        assert!(!saver.edit("remote".to_string()));
    }
}
