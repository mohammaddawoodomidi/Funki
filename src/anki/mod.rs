// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! Anki `.apkg` / `.colpkg` support, implemented without any C libraries.
pub mod export;
pub mod import;
pub mod proto;
pub mod sqlite_read;
pub mod sqlite_write;
pub mod template;
