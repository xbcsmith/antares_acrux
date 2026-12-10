// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Sandboxed Rhai engine configuration.

use rhai::Engine;
use rhai::packages::{Package, StandardPackage};

/// Resource limits applied to every script run.
///
/// # Examples
///
/// ```
/// use acrux_script::SandboxLimits;
///
/// let limits = SandboxLimits::default();
/// assert_eq!(limits.max_operations, 50_000);
/// assert_eq!(limits.max_call_levels, 32);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SandboxLimits {
    /// Maximum operations per call.
    pub max_operations: u64,
    /// Maximum nested function call depth.
    pub max_call_levels: usize,
    /// Maximum expression nesting depth at global level.
    pub max_expr_depth: usize,
    /// Maximum expression nesting depth inside functions.
    pub max_function_expr_depth: usize,
    /// Maximum string length.
    pub max_string_size: usize,
    /// Maximum array length.
    pub max_array_size: usize,
    /// Maximum object-map size.
    pub max_map_size: usize,
}

impl Default for SandboxLimits {
    fn default() -> Self {
        Self {
            max_operations: 50_000,
            max_call_levels: 32,
            max_expr_depth: 64,
            max_function_expr_depth: 32,
            max_string_size: 16_384,
            max_array_size: 1_024,
            max_map_size: 1_024,
        }
    }
}

/// Builds a Rhai engine with only safe standard packages and strict limits.
///
/// The engine has no file, OS, network, module, or time access, `eval` is
/// disabled, and `print`/`debug` are no-ops.
///
/// # Examples
///
/// ```
/// use acrux_script::{sandboxed_engine, SandboxLimits};
///
/// let engine = sandboxed_engine(&SandboxLimits::default());
/// assert_eq!(engine.eval::<i64>("1 + 2").expect("evaluates"), 3);
/// assert!(engine.eval::<i64>("eval(\"1\")").is_err());
/// ```
#[must_use]
pub fn sandboxed_engine(limits: &SandboxLimits) -> Engine {
    let mut engine = Engine::new_raw();
    engine.register_global_module(StandardPackage::new().as_shared_module());
    engine.disable_symbol("eval");
    engine.on_print(|_| {});
    engine.on_debug(|_, _, _| {});
    engine.set_max_operations(limits.max_operations);
    engine.set_max_call_levels(limits.max_call_levels);
    engine.set_max_expr_depths(limits.max_expr_depth, limits.max_function_expr_depth);
    engine.set_max_string_size(limits.max_string_size);
    engine.set_max_array_size(limits.max_array_size);
    engine.set_max_map_size(limits.max_map_size);
    engine
}

/// A syntax error found by [`check_syntax`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyntaxDiagnostic {
    /// 1-based source line, or 1 when the parser reports no position.
    pub line: usize,
    /// 1-based column, when known.
    pub column: Option<usize>,
    /// What the parser rejected.
    pub message: String,
}

/// Compiles `source` under the sandbox limits without running it.
///
/// # Errors
///
/// Returns the first [`SyntaxDiagnostic`] when the source does not compile.
///
/// # Examples
///
/// ```
/// use acrux_script::check_syntax;
///
/// assert!(check_syntax("fn on_used(ctx, event) {}").is_ok());
/// let error = check_syntax("fn on_used(ctx, event) {\n    let = 1;\n}").unwrap_err();
/// assert_eq!(error.line, 2);
/// ```
pub fn check_syntax(source: &str) -> Result<(), SyntaxDiagnostic> {
    sandboxed_engine(&SandboxLimits::default())
        .compile(source)
        .map(|_| ())
        .map_err(|err| {
            let position = err.position();
            SyntaxDiagnostic {
                line: position.line().unwrap_or(1),
                column: position.position(),
                message: err.err_type().to_string(),
            }
        })
}
