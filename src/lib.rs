// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! Funki's non-UI logic. Everything here is testable without a window.
pub mod anki;
pub mod core;

/// Who wrote Funki and under which licence. Shown in Settings and at the top of the log, so a
/// copy that drops the notice also has to change the program. (A visible reminder, not a lock.)
pub const ORIGIN: &str = "Funki by MDO, MIT licence";
