//! JSON in/out for a layer, so a profile can be diffed or stored outside the
//! device. Uses serde's derived representation of [`KeySlot`].

use crate::error::Error;
use crate::keymap::Layer;

pub fn layer_to_json(layer: &Layer) -> Result<String, Error> {
    serde_json::to_string_pretty(layer).map_err(|e| Error::Json(e.to_string()))
}

pub fn layer_from_json(text: &str) -> Result<Layer, Error> {
    serde_json::from_str(text).map_err(|e| Error::Json(e.to_string()))
}
