# AGENTS.md - AI Agent Development Guidelines

**CRITICAL**: Mandatory rules for AI agents working on Acrux. Non-compliance
will result in rejected code.

---

## Critical Rules

## Rule 0: Use the Agent Harness Tools

Use the tools provided by the agent harness. Do not write custom scripts for tasks that can be accomplished with the agent
tools.

### Rule 1: File Extensions

- Use `.yaml` for ALL YAML files (NOT `.yml`)
- Use `.md` for ALL Markdown files (NOT `.MD`, `.markdown`)
- Use `.rs` for ALL Rust files

CI/CD pipelines expect `.yaml`. Using `.yml` causes build failures.

### Rule 2: Markdown File Naming

- Use `lowercase_with_underscores.md` for all documentation files
- `README.md` is the ONLY exception to the lowercase rule
- Never use CamelCase, kebab-case, spaces, or uppercase

Inconsistent naming breaks documentation links.

### Rule 3: No Emojis

- No emojis in code, comments, documentation, or commit messages
- Exception: This AGENTS.md file only

Emojis cause encoding issues and break tooling.

### Rule 4: Quality Gates (ALL Must Pass)

Run in this order before claiming any task complete:

```bash
cargo fmt --all
cargo check --all-targets --all-features
cargo clippy --all-targets --all-features -- -D warnings
cargo test -p acrux --lib
```

**Dependency audit**: run `cargo audit --deny warnings` (or `make audit`) before
releasing or when changing dependencies. It fails on any advisory or warning in
the dependency tree. Install the tool once with `cargo install cargo-audit`.

**MANDATORY**: All Markdown files must pass linting and formatting checks:

```bash
markdownlint --fix --config .markdownlint.json "${FILE}"
prettier --write --parser markdown --prose-wrap always "${FILE}"
```

Stop immediately and fix if any command fails.

### Rule 5: No Backward Compatability

NO BACKWARD COMPATABILITY unless specified by user.
Project is under development with no user base.

### Rule 6: Documentation is Mandatory

- Update `docs/explanation/implementation.md` for every feature or task
- Add `///` doc comments to every public function, struct, enum, and module
- Include runnable examples in doc comments (they are compiled by `cargo test`)
- Never skip documentation because "code is self-documenting"



---

## Rust Coding Standards

### Error Handling

- Use `Result<T, E>` for all recoverable errors
- Use `?` for error propagation
- Use `thiserror` for custom error types
- Never use `unwrap()` or `expect()` without a justification comment
- Never ignore errors with `let _ =`
- Never use `panic!` for recoverable errors

```rust
// Correct pattern
use thiserror::Error;

#[derive(Error, Debug)]
pub enum ConfigError {
    #[error("Failed to read config file: {0}")]
    ReadError(String),
    #[error("Invalid YAML syntax: {0}")]
    ParseError(String),
}

pub fn load_config(path: &str) -> Result<Config, ConfigError> {
    let contents = std::fs::read_to_string(path)
        .map_err(|e| ConfigError::ReadError(e.to_string()))?;
    let config: Config = serde_yaml::from_str(&contents)
        .map_err(|e| ConfigError::ParseError(e.to_string()))?;
    config.validate()?;
    Ok(config)
}

// Acceptable: unwrap with explicit justification
pub fn get_app_version() -> String {
    // SAFETY: Set at compile time, cannot fail
    env!("CARGO_PKG_VERSION").to_string()
}
```

### Doc Comments

Every public function, struct, enum, and module must have a `///` doc comment:

````rust
/// One-line description.
///
/// Longer explanation of behavior and purpose.
///
/// # Arguments
///
/// * `param` - Description
///
/// # Returns
///
/// Description of return value
///
/// # Errors
///
/// Returns `ErrorType` if condition
///
/// # Examples
///
/// ```
/// use acrux::module::function;
///
/// let result = function(arg);
/// assert_eq!(result, expected);
/// ```
pub fn function(param: Type) -> Result<ReturnType, Error> {
    // Implementation
}
````

### Testing Standards

Write the smallest set of tests that would fail if the logic were wrong.

**Test:**

- Logic that parses, validates, filters, maps, or decides (including error
  classification and state transitions)
- Branches that change behavior
- Public wire formats and schemas (YAML, JSON, SARIF, CycloneDX)
- One focused regression test per bug fix

**Do not test:**

- Pass-through or orchestration code, constructors, wiring, or config plumbing
- That a mock was called, or that a constructor returned a value
- Test helpers, fakes, or mocks
- Code that restates the implementation (exact prompt text, rule file contents)

**Rules:**

- One table-driven test per behavior. Add new variants, languages, or aliases as
  table rows, never as new `#[test]` functions.
- Prefer real code, `tempfile` dirs, and in-memory fakes over mocks. No network
  calls in tests.
- Put tests next to the code (`mod tests` or the existing test file). Do not
  create `*_coverage.rs` or `*_additional.rs` files.
- If test code is more than about 2x the size of the code under test, prune
  before adding more.
- When asked to add tests, add only the few that cover the new logic.
- Name tests `test_{function}_{condition}_{expected}`.

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_config_with_various_inputs_returns_expected() {
        let cases = [
            ("key: value", true),
            ("invalid: : yaml", false),
            ("", false),
        ];
        for (input, expect_ok) in cases {
            assert_eq!(parse_config(input).is_ok(), expect_ok, "input: {input:?}");
        }
    }
}
```

---

## Documentation Organization (Diataxis)

Place documentation in the correct category:

| Directory           | Purpose                                        | Examples                                 |
| ------------------- | ---------------------------------------------- | ---------------------------------------- |
| `docs/tutorials/`   | Learning-oriented, step-by-step lessons        | `getting_started.md`                     |
| `docs/how-to/`      | Task-oriented, problem-solving recipes         | `setup_monitoring.md`                    |
| `docs/explanation/` | Understanding-oriented, conceptual discussion  | `phase4_observability_implementation.md` |
| `docs/reference/`   | Information-oriented, technical specifications | `api_specification.md`                   |

Implementation summaries created by AI agents belong in `docs/explanation/`.

---

## Git Conventions

Do not run git commands. The user handles all git interactions.

---

## Living Document

This file is updated as new patterns emerge.

You are a master Rust developer. Follow these rules precisely. All
implementation summaries go in `docs/explanation/` with lowercase filenames.
