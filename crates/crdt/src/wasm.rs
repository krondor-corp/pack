use wasm_bindgen::prelude::*;
use yrs::updates::decoder::Decode;
use yrs::updates::encoder::Encode;
use yrs::{Doc, GetString, ReadTxn, Text, Transact, Update};

#[wasm_bindgen]
pub struct CrdtDoc {
    doc: Doc,
}

#[wasm_bindgen]
impl CrdtDoc {
    /// Create a new doc, optionally with initial text content.
    #[wasm_bindgen(constructor)]
    pub fn new(initial_content: Option<String>) -> CrdtDoc {
        let doc = Doc::new();
        if let Some(text) = initial_content {
            let content = doc.get_or_insert_text("content");
            let mut txn = doc.transact_mut();
            content.push(&mut txn, &text);
        }
        CrdtDoc { doc }
    }

    /// Create a doc from a full state (as received from server).
    #[wasm_bindgen(js_name = "fromState")]
    pub fn from_state(state: &[u8]) -> Result<CrdtDoc, JsValue> {
        let doc = Doc::new();
        let update = Update::decode_v1(state)
            .map_err(|e| JsValue::from_str(&format!("decode error: {e}")))?;
        {
            let mut txn = doc.transact_mut();
            txn.apply_update(update)
                .map_err(|e| JsValue::from_str(&format!("apply error: {e:?}")))?;
        }
        Ok(CrdtDoc { doc })
    }

    /// Get the current text content.
    #[wasm_bindgen(js_name = "getText")]
    pub fn get_text(&self) -> String {
        let content = self.doc.get_or_insert_text("content");
        let txn = self.doc.transact();
        content.get_string(&txn)
    }

    /// Replace the full text and return the update bytes to send to server.
    #[wasm_bindgen(js_name = "setText")]
    pub fn set_text(&self, text: &str) -> Vec<u8> {
        let content = self.doc.get_or_insert_text("content");
        let mut txn = self.doc.transact_mut();
        let len = content.get_string(&txn).len() as u32;
        if len > 0 {
            content.remove_range(&mut txn, 0, len);
        }
        content.push(&mut txn, text);
        txn.encode_update_v1()
    }

    /// Apply a remote update (from SSE).
    #[wasm_bindgen(js_name = "applyUpdate")]
    pub fn apply_update(&self, update: &[u8]) -> Result<(), JsValue> {
        let update = Update::decode_v1(update)
            .map_err(|e| JsValue::from_str(&format!("decode error: {e}")))?;
        let mut txn = self.doc.transact_mut();
        txn.apply_update(update)
            .map_err(|e| JsValue::from_str(&format!("apply error: {e:?}")))?;
        Ok(())
    }

    /// Encode the full state (for reconnect scenarios).
    #[wasm_bindgen(js_name = "encodeState")]
    pub fn encode_state(&self) -> Vec<u8> {
        let txn = self.doc.transact();
        txn.encode_state_as_update_v1(&yrs::StateVector::default())
    }
}
