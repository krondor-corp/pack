use yrs::updates::decoder::Decode;
use yrs::updates::encoder::Encode;
use yrs::{GetString, ReadTxn, Text, Transact, Update};

pub use yrs::Doc;

/// Create a new yrs Doc with a "content" text field, optionally populated.
pub fn new_doc(initial_content: Option<&str>) -> Doc {
    let doc = Doc::new();
    if let Some(text) = initial_content {
        let content = doc.get_or_insert_text("content");
        let mut txn = doc.transact_mut();
        content.push(&mut txn, text);
    }
    doc
}

/// Rebuild a Doc from a full state, as produced by [`encode_state`]. The
/// result shares the original's edit history, so updates made against the
/// original still apply.
pub fn from_state(state: &[u8]) -> Result<Doc, yrs::encoding::read::Error> {
    let doc = Doc::new();
    apply_update(&doc, state)?;
    Ok(doc)
}

/// Get the text content from a Doc.
pub fn get_text(doc: &Doc) -> String {
    let content = doc.get_or_insert_text("content");
    let txn = doc.transact();
    content.get_string(&txn)
}

/// Replace the entire text content of a Doc and return the update bytes.
pub fn set_text(doc: &Doc, text: &str) -> Vec<u8> {
    let content = doc.get_or_insert_text("content");
    let mut txn = doc.transact_mut();
    let len = content.get_string(&txn).len() as u32;
    if len > 0 {
        content.remove_range(&mut txn, 0, len);
    }
    content.push(&mut txn, text);
    txn.encode_update_v1()
}

/// Encode the full state of a Doc as bytes.
pub fn encode_state(doc: &Doc) -> Vec<u8> {
    let txn = doc.transact();
    txn.encode_state_as_update_v1(&yrs::StateVector::default())
}

/// Encode the state vector (for diffing).
pub fn encode_state_vector(doc: &Doc) -> Vec<u8> {
    let txn = doc.transact();
    txn.state_vector().encode_v1()
}

/// Encode an update relative to a remote state vector.
pub fn encode_diff(doc: &Doc, remote_sv: &[u8]) -> Result<Vec<u8>, yrs::encoding::read::Error> {
    let sv = yrs::StateVector::decode_v1(remote_sv)?;
    let txn = doc.transact();
    Ok(txn.encode_state_as_update_v1(&sv))
}

/// Apply a binary update to a Doc.
pub fn apply_update(doc: &Doc, update: &[u8]) -> Result<(), yrs::encoding::read::Error> {
    let update = Update::decode_v1(update)?;
    let mut txn = doc.transact_mut();
    txn.apply_update(update)
        .map_err(|_| yrs::encoding::read::Error::EndOfBuffer(0))?;
    Ok(())
}

/// Browser bindings (`CrdtDoc`) — only in the islands (wasm) build; the
/// server consumes the plain functions above natively.
#[cfg(feature = "islands")]
pub mod bindings;
