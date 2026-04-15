use std::collections::BTreeMap;

use pack_core::database::models::{FsNode, LsOptions};
use pack_core::database::types::FsPath;
use pack_core::database::Database;
use uuid::Uuid;

pub struct TreeEntry {
    pub path: FsPath,
    pub name: String,
    pub depth: usize,
    pub is_folder: bool,
}

pub async fn load(db: &Database, user_id: Uuid) -> Vec<TreeEntry> {
    let nodes = FsNode::ls(db, &FsPath::root(), &LsOptions { deep: true }, user_id)
        .await
        .unwrap_or_default();

    // Collect: path -> is_folder. Real rows first.
    let mut map: BTreeMap<String, bool> = BTreeMap::new();
    for n in &nodes {
        map.insert(n.path().as_str().to_string(), n.is_folder());
    }

    // Synthesize virtual ancestor folders.
    let existing: Vec<String> = map.keys().cloned().collect();
    for path in existing {
        let mut segs: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
        segs.pop();
        let mut acc = String::new();
        for s in segs {
            acc.push('/');
            acc.push_str(s);
            map.entry(acc.clone()).or_insert(true);
        }
    }

    map.into_iter()
        .filter_map(|(path, is_folder)| {
            let fs_path = FsPath::new(&path).ok()?;
            let depth = path.matches('/').count().saturating_sub(1);
            let name = fs_path.name().to_string();
            Some(TreeEntry {
                path: fs_path,
                name,
                depth,
                is_folder,
            })
        })
        .collect()
}
