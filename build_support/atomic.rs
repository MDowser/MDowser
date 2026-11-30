// Copyright (c) 2026 MDowser
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `atomic`: the one atomic-write invariant shared by the build generators.
//!
//! Both `gen_icons` (committed `assets/icons/`) and `gen_fonts` (`OUT_DIR`)
//! can be written by two cargo invocations at once (debug + release, build +
//! clippy). A truncate-then-write could expose a half-written PNG or Brotli
//! blob to the other build. A temp file carrying this process' PID, renamed
//! into place only when complete, makes every reader see either the old file
//! or the new one.

use std::fs;
use std::path::Path;

/// Writes `bytes` through a sibling temp file and a rename.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("generated");
    let tmp = path.with_file_name(format!(".{name}.tmp.{}", std::process::id()));
    fs::write(&tmp, bytes).map_err(|e| format!("write {}: {e}", tmp.display()))?;
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("rename {}: {e}", path.display()));
    }
    Ok(())
}
