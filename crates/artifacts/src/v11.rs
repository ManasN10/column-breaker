//! Manifest schema v11, written by dbt 1.7.
//!
//! Every field this tool reads has the same name and shape in v11 and v12, so
//! this reader only exists to be the place where a difference would go.

use crate::manifest::RawManifest;

pub(crate) fn read(text: &str) -> Result<RawManifest, serde_json::Error> {
    crate::v12::read(text)
}
