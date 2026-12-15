// SPDX-License-Identifier: Apache-2.0

//! COC (Codernic Sovereign Packaging) manifest and capability resolution.

pub mod coc_bundle;
pub mod manifest;
pub mod manifest_json;
pub mod ui_manifest;
pub mod universal_caf;
pub mod universal_caf_run;

pub use coc_bundle::{pack_deterministic_bundle, scaffold_coc_manifests, verify_coc_lock};
pub use manifest::*;
pub use ui_manifest::UiManifestConfig;
pub use universal_caf::{build_universal_caf, encode_universal_caf_v2, CafEntry, UniversalCafReport, MAGIC_HCAF_V2};
pub use universal_caf_run::{
    inspect_universal_caf, inspect_universal_caf_with_env_trust, run_universal_caf,
    run_universal_caf_with_env_trust, UniversalCafIndex,
};
