// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Structured errors returned by the scripting subsystem.

use acrux_domain::types::ContentId;
use thiserror::Error;

/// Errors returned by the Acrux scripting subsystem.
///
/// # Examples
///
/// ```
/// use acrux_script::{ScriptError, ScriptLibrary};
/// use acrux_domain::types::ContentId;
///
/// let mut library = ScriptLibrary::new();
/// let id = ContentId::new("broken").expect("valid slug");
/// let err = library.compile(id, "fn (").unwrap_err();
/// assert!(matches!(err, ScriptError::Compile { .. }));
/// ```
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum ScriptError {
    /// The script failed to compile (syntax error).
    #[error("script `{script}` failed to compile: {message}")]
    Compile {
        /// Script identifier.
        script: ContentId,
        /// Compiler message including line information.
        message: String,
    },
    /// The script is not present in the library.
    #[error("unknown script `{0}`")]
    UnknownScript(ContentId),
    /// The script does not define the requested entry point.
    #[error("script `{script}` does not define `{function}` with {arity} parameter(s)")]
    MissingFunction {
        /// Script identifier.
        script: ContentId,
        /// Missing function name.
        function: String,
        /// Expected parameter count.
        arity: usize,
    },
    /// The script exceeded the maximum operation count.
    #[error("script `{script}` function `{function}` exceeded the operation limit")]
    OperationLimit {
        /// Script identifier.
        script: ContentId,
        /// Function being run.
        function: String,
    },
    /// The script exceeded a size, depth, or queue limit.
    #[error("script `{script}` function `{function}` exceeded a limit: {message}")]
    LimitExceeded {
        /// Script identifier.
        script: ContentId,
        /// Function being run.
        function: String,
        /// Description of the limit.
        message: String,
    },
    /// Any other evaluation failure.
    #[error("script `{script}` function `{function}` failed: {message}")]
    Runtime {
        /// Script identifier.
        script: ContentId,
        /// Function being run.
        function: String,
        /// Failure description.
        message: String,
    },
    /// A script file or directory could not be read.
    #[error("script I/O error at `{path}`: {message}")]
    Io {
        /// Offending path.
        path: String,
        /// Failure description.
        message: String,
    },
}
