// Copyright (c) Tadeop. All rights reserved.
// Tree-sitter Rust binding for Helonium (.hl).

use tree_sitter_language::LanguageFn;

extern "C" {
    fn tree_sitter_helonium() -> *const ();
}

/// The tree-sitter [`LanguageFn`] for Helonium (`source.helonium`).
pub const LANGUAGE: LanguageFn = unsafe { LanguageFn::from_raw(tree_sitter_helonium) };

/// The syntax highlighting query for Helonium.
pub const HIGHLIGHTS_QUERY: &str = include_str!("../../queries/highlights.scm");

/// The local variable scope query for Helonium.
pub const LOCALS_QUERY: &str = include_str!("../../queries/locals.scm");

/// The symbol tags query for Helonium.
pub const TAGS_QUERY: &str = include_str!("../../queries/tags.scm");

/// The node types metadata JSON.
pub const NODE_TYPES: &str = include_str!("../../src/node-types.json");
