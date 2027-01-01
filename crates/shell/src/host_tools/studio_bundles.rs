//! Host-owned developer bundle snapshots. These are local installs, never
//! signed catalog releases. Source trees remain in the author's workspace;
//! admitted bytes and DevTag receipts stay outside every app's storage jail.
use super::{studio::scoped::Workspace, SYSTEM};
use crate::ai_host::app_peers::{
    host_tools::{CallerKind, HostToolCall},
    TurnTrigger,
};
use crate::dev_mode::DevTag;
use crate::system_chat::session::SYSTEM_SESSION;
use octosense_app_policy::{AppManifest, AppPolicy, HostLimits, RefuseAllSignatures};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

pub const MAX_FILES: usize = 128;
pub const MAX_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_FILE_BYTES: usize = 512 * 1024;
pub const MAX_SOURCE_BYTES: usize = 64 * 1024;
/// Profile id stamping bundles installed explicitly by the person inside the
/// trusted OctoSense Studio app (Creator Sandbox, ADR 0016 §2).
pub const CREATOR_TAG_PROFILE: &str = "studio-creator-sandbox";
static INSTALL_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Identity comes from broker/session stamping, never tool arguments.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Owner {
    pub app: String,
    pub account: Option<String>,
    pub session: String,
    pub context: Option<String>,
}
impl Owner {
    pub fn of(call: &HostToolCall) -> Self {
        Self {
            app: call.calling_app.clone(),
            account: call.account.clone(),
            session: call.session_id.clone(),
            context: call.context_id.clone(),
        }
    }
}

pub struct Bundle {
    pub id: String,
    pub name: String,
    pub version: String,
    pub digest: String,
    pub root: PathBuf,
    pub source: String,
    pub policy: AppPolicy,
    pub owner: Owner,
    pub dev_tag: DevTag,
    /// Installed snapshots are retained; temporary previews remove theirs.
    retained: std::sync::atomic::AtomicBool,
}
impl Bundle {
    pub fn valid(&self) -> bool {
        self.dev_tag.profile_id == CREATOR_TAG_PROFILE
            || (crate::dev_mode::tag_valid(&self.dev_tag)
                && crate::dev_mode::grants_all(super::app_of_peer(&self.owner.app)))
    }
    pub fn summary(&self) -> Value {
        json!({"app_id":self.id,"name":self.name,"version":self.version,
            "digest":self.digest,"source_modified":false,"admission":"local_developer",
            "capabilities":self.policy.capabilities,"publisher_signed":false})
    }

    fn check_summary(&self, main_changed: Option<bool>) -> Value {
        let mut summary = self.summary();
        if let Some(changed) = main_changed {
            summary["main_splash_changed_from_saved"] = json!(changed);
            if !changed {
                summary["hint"] = json!(
                    "main.splash matches the saved revision. If a code change was requested, \
                     re-read this folder's files, reapply the edit here and check again before opening."
                );
            }
        }
        summary
    }
}
impl Drop for Bundle {
    fn drop(&mut self) {
        if !self.retained.load(std::sync::atomic::Ordering::Acquire) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }
}
fn base() -> Result<PathBuf, String> {
    crate::octosense::paths::private_dir("studio").map_err(|e| e.to_string())
}
/// Scratch storage for one VM check: private, under an unpredictable name,
/// and removed by the check. A crash can leave one behind, so the first check
/// of a run clears what earlier runs left.
pub(crate) fn check_scratch() -> Result<PathBuf, String> {
    static SWEPT: std::sync::Once = std::sync::Once::new();
    let root = base()?;
    SWEPT.call_once(|| {
        let _ = std::fs::remove_dir_all(root.join("checks"));
    });
    private_child(
        &private_child(&root, "checks")?,
        &uuid::Uuid::new_v4().to_string(),
    )
}
fn private_child(parent: &Path, child: &str) -> Result<PathBuf, String> {
    let path = parent.join(child);
    std::fs::create_dir_all(&path).map_err(|e| e.to_string())?;
    let meta = std::fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
    if !meta.is_dir() || meta.file_type().is_symlink() {
        return Err("studio directory must be private and real".into());
    }
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700))
        .map_err(|e| e.to_string())?;
    Ok(path)
}
fn valid_id(id: &str) -> Result<(), String> {
    if !id.starts_with("dev.studio.")
        || id.len() > 100
        || id.len() <= 11
        || !id.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'-' | b'_')
        })
    {
        return Err("developer app ids must be under dev.studio.*".into());
    }
    crate::apps::check_script_app_id(id)
}

/// Only agent-authored workspace submissions can be repaired in place. Keep
/// opening saved projects and installed receipts independent of authoring advice.
pub fn stage(
    scope: &Workspace,
    relative: &str,
    owner: Owner,
    tag: DevTag,
) -> Result<Arc<Bundle>, String> {
    stage_with_expected_id(scope, relative, owner, tag, None)
}

fn stage_with_expected_id(
    scope: &Workspace,
    relative: &str,
    owner: Owner,
    tag: DevTag,
    expected_id: Option<&str>,
) -> Result<Arc<Bundle>, String> {
    let bundle = stage_snapshot_inner(scope, relative, owner, tag, false)?;
    lint_authored_source_with_id(&bundle.source, expected_id, &bundle.id)?;
    Ok(bundle)
}

/// Admit and lint a bundle as an authored one is, and say which limits its
/// preview would run under.
#[cfg(test)]
pub(crate) fn check_authored_bundle(
    dir: &Path,
) -> Result<(String, crate::studio::apps::IsolateLimits), String> {
    let owner = Owner {
        app: "system".into(),
        session: SYSTEM_SESSION.into(),
        account: None,
        context: None,
    };
    let tag = DevTag {
        profile_id: CREATOR_TAG_PROFILE.into(),
        since: 0,
    };
    let bundle = admit_snapshot(dir.to_path_buf(), owner, tag, None)?;
    lint_authored_source(&bundle.source)?;
    Ok((bundle.id.clone(), isolate_limits(&bundle)))
}

#[cfg(test)]
pub(crate) fn check_authored_source(source: &str) -> Result<(), String> {
    lint_splash_source(source, true)?;
    lint_authored_source(source)
}

const MAX_BATCHED_LINT_ERRORS: usize = 8;

fn push_lint_error(errors: &mut Vec<String>, msg: String) {
    if !errors.contains(&msg) {
        errors.push(msg);
    }
}

fn format_lint_errors(mut errors: Vec<String>) -> Result<(), String> {
    match errors.len() {
        0 => Ok(()),
        1 => Err(errors.pop().unwrap()),
        total => {
            let shown: Vec<String> = errors.into_iter().take(MAX_BATCHED_LINT_ERRORS).collect();
            let extra = total.saturating_sub(shown.len());
            let mut out = format!(
                "main.splash has {total} static issues (fix all before rechecking):\n- {}",
                shown.join("\n- ")
            );
            if extra > 0 {
                out.push_str(&format!("\n- ...and {extra} more"));
            }
            Err(out)
        }
    }
}

fn lint_authored_source(source: &str) -> Result<(), String> {
    lint_authored_source_with_id(source, None, "")
}

fn lint_authored_source_with_id(
    source: &str,
    expected_id: Option<&str>,
    actual_id: &str,
) -> Result<(), String> {
    let code = scrub_splash(source)?;
    let tokens = splash_tokens(&code);
    let mut errors = Vec::new();
    if let Some(id) = expected_id.filter(|id| *id != actual_id) {
        push_lint_error(
            &mut errors,
            format!("manifest.json: Use the assigned Studio project ID \"{id}\" (found \"{actual_id}\")."),
        );
    }
    if let Err(err) = lint_deferred_restore(source) {
        push_lint_error(&mut errors, err);
    }
    collect_premature_container_close(&code, &mut errors);
    collect_pixel_shaders(&code, &mut errors);
    collect_reserved_bindings(&tokens, &mut errors);
    collect_unsupported_widgets(&tokens, &mut errors);
    collect_draw_override_syntax(&code, &mut errors);
    collect_js_ternary(&code, &mut errors);
    collect_unsupported_methods(&code, &mut errors);
    collect_invalid_theme_fonts(&code, &mut errors);
    collect_js_template_strings(source, &mut errors);
    if let Err(err) = lint_has_root_widget(&tokens) {
        push_lint_error(&mut errors, err);
    }
    collect_ui_targets(&tokens, &mut errors);
    collect_ui_calls_outside_handlers(&tokens, &mut errors);
    collect_render_targets(&code, &mut errors);
    collect_conditional_and_scroll_traps(&tokens, &mut errors);
    collect_direct_widget_wrap(&tokens, &mut errors);
    collect_invalid_widget_props(&tokens, &mut errors);
    format_lint_errors(errors)
}

fn collect_direct_widget_wrap(tokens: &[&str], errors: &mut Vec<String>) {
    use std::collections::HashSet;

    const WRAP_WIDGETS: &[&str] = &[
        "Label",
        "View",
        "RoundedView",
        "SolidView",
        "ScrollYView",
        "ScrollXView",
        "ScrollXYView",
        "GestureView",
        "Button",
        "ButtonFlat",
        "ButtonFlatter",
        "TextInput",
    ];
    if !tokens.contains(&"wrap") {
        return;
    }
    let mut shadowed = HashSet::new();
    for w in tokens.windows(2) {
        if matches!(w, ["let" | "fn", name] if WRAP_WIDGETS.contains(name)) {
            shadowed.insert(w[1]);
        }
    }
    let mut stack: Vec<Option<&str>> = Vec::new();
    for (i, token) in tokens.iter().enumerate() {
        match *token {
            "{" => {
                let owner = tokens[..i]
                    .last()
                    .copied()
                    .filter(|name| {
                        WRAP_WIDGETS.contains(name)
                            && !shadowed.contains(name)
                            && !tokens[..i.saturating_sub(1)].ends_with(&["."])
                    });
                stack.push(owner);
            }
            "}" => {
                stack.pop();
            }
            "wrap"
                if !tokens[..i].ends_with(&["."])
                    && tokens[i + 1..].starts_with(&[":"])
                    && !tokens[i + 1..].starts_with(&[":", "="]) =>
            {
                if let Some(Some(kind)) = stack.last() {
                    push_lint_error(
                        errors,
                        format!(
                            "main.splash: {kind} has no direct wrap property. Use \
                             flow: Flow.Right {{ wrap: true }} with width: Fill and height: Fit. \
                             Test a populated row with a long title."
                        ),
                    );
                }
            }
            _ => {}
        }
    }
}

/// Catch common hallucinated widget properties (`id:` instead of `name :=`,
/// `on_tap:` on ButtonFlat instead of `on_click:`, and `placeholder:` on
/// TextInput instead of `empty_text:`).
fn collect_invalid_widget_props(tokens: &[&str], errors: &mut Vec<String>) {
    const WIDGETS: &[&str] = &[
        "View",
        "SolidView",
        "RoundedView",
        "ScrollYView",
        "ScrollXView",
        "ScrollXYView",
        "GestureView",
        "Label",
        "LinkLabel",
        "Button",
        "ButtonFlat",
        "ButtonFlatter",
        "TextInput",
        "CheckBox",
        "Slider",
        "Hr",
    ];
    let mut stack: Vec<Option<&str>> = Vec::new();
    for (i, tok) in tokens.iter().enumerate() {
        match *tok {
            "{" => {
                let owner = tokens[..i].last().copied().filter(|name| {
                    WIDGETS.contains(name) && !tokens[..i.saturating_sub(1)].ends_with(&["."])
                });
                stack.push(owner);
            }
            "}" => {
                stack.pop();
            }
            "id" if !tokens[..i].ends_with(&["."])
                && tokens[i + 1..].starts_with(&[":"])
                && !tokens[i + 1..].starts_with(&[":", "="]) =>
            {
                if let Some(Some(kind)) = stack.last() {
                    push_lint_error(
                        errors,
                        format!(
                            "main.splash: {kind} has no `id:` property in Splash; bind widget IDs as `name := {kind}{{...}}` inside the widget tree."
                        ),
                    );
                }
            }
            "on_tap"
                if !tokens[..i].ends_with(&["."])
                    && tokens[i + 1..].starts_with(&[":"])
                    && !tokens[i + 1..].starts_with(&[":", "="]) =>
            {
                if let Some(Some(kind @ ("Button" | "ButtonFlat" | "ButtonFlatter"))) = stack.last()
                {
                    push_lint_error(
                        errors,
                        format!(
                            "main.splash: {kind} uses `on_click: || ...`, not `on_tap:` (`on_tap: |x, y|` is for GestureView)."
                        ),
                    );
                }
            }
            "placeholder"
                if !tokens[..i].ends_with(&["."])
                    && tokens[i + 1..].starts_with(&[":"])
                    && !tokens[i + 1..].starts_with(&[":", "="]) =>
            {
                if let Some(Some("TextInput")) = stack.last() {
                    push_lint_error(
                        errors,
                        "main.splash: TextInput uses `empty_text: \"...\"`, not `placeholder:`."
                            .into(),
                    );
                }
            }
            _ => {}
        }
    }
}

const STUDIO_CONTAINERS: &[&str] = &[
    "View",
    "RoundedView",
    "SolidView",
    "ScrollYView",
    "ScrollXView",
    "ScrollXYView",
    "GestureView",
];

fn premature_container_line(raw: &str, child: &str) -> Option<&'static str> {
    let trimmed = raw.trim();
    let (head, props) = trimmed.strip_suffix('}')?.split_once('{')?;
    let kind_raw = head.rsplit_once(":=").map_or(head, |(_, rhs)| rhs).trim();
    let kind = STUDIO_CONTAINERS.iter().copied().find(|k| *k == kind_raw)?;
    if props.contains(['{', '}']) || !splash_tokens(props).windows(2).any(|w| w == ["flow", ":"]) {
        return None;
    }
    if child.len() - child.trim_start().len() <= raw.len() - raw.trim_start().len() {
        return None;
    }
    match splash_tokens(child).as_slice() {
        [name, "{", ..] | [_, ":", "=", name, "{", ..]
            if name.starts_with(|c: char| c.is_ascii_uppercase()) => Some(kind),
        ["for" | "if", ..] => Some(kind),
        _ => None,
    }
}

/// Catch single-line containers with `flow:` that close `}` immediately before
/// strictly more-indented child widgets even when overall braces balance (a
/// common broken repair where the model deletes a later `}` instead of opening
/// the container properly). Collects all occurrences in one pass.
fn collect_premature_container_close(code: &str, errors: &mut Vec<String>) {
    let mut lines = code
        .lines()
        .enumerate()
        .filter(|(_, s)| !s.trim().is_empty())
        .peekable();
    while let Some((i, raw)) = lines.next() {
        let Some(&(child_i, child)) = lines.peek() else {
            break;
        };
        if let Some(kind) = premature_container_line(raw, child) {
            push_lint_error(
                errors,
                format!(
                    "main.splash:{}: {kind} has flow: but closes '}}' on the same line before its indented child on line {}. Remove the premature '}}' on line {} and close {kind} after its children.",
                    i + 1,
                    child_i + 1,
                    i + 1
                ),
            );
        }
    }
}

/// Reject common GLSL shader hallucinations in `pixel: fn(...)` bodies:
/// non-empty parameter lists, placing `pixel:` directly on a widget outside
/// `draw_*`, or calling Splash script functions inside GPU shaders.
fn collect_pixel_shaders(code: &str, errors: &mut Vec<String>) {
    if !code.contains("pixel:") && !code.contains("pixel :") {
        return;
    }
    const DIRECT_WIDGETS: &[&str] = &[
        "View",
        "RoundedView",
        "SolidView",
        "ScrollYView",
        "ScrollXView",
        "ScrollXYView",
        "GestureView",
        "Label",
        "LinkLabel",
        "Button",
        "ButtonFlat",
        "ButtonFlatter",
        "TextInput",
    ];
    const SCRIPT_ONLY_CALLS: &[&str] = &[
        "time_now",
        "local_time",
        "start_timeout",
        "start_interval",
        "stop_timer",
        "parse_json",
        "to_json",
        "set_text",
        "set_visible",
        "print",
        "format",
        "regex",
    ];
    let tokens = splash_tokens(code);
    let mut blocks: Vec<Option<&str>> = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        match tokens[i] {
            "{" => {
                let owner = match &tokens[..i] {
                    [.., name, "+", ":"] | [.., name, ":"] => Some(*name),
                    [.., name] if name.starts_with(|c: char| c.is_ascii_uppercase()) => Some(*name),
                    _ => None,
                };
                blocks.push(owner);
                i += 1;
            }
            "}" => {
                blocks.pop();
                i += 1;
            }
            "pixel" if tokens[i + 1..].starts_with(&[":", "fn", "("]) => {
                if let Some(Some(parent)) = blocks.last() {
                    if DIRECT_WIDGETS.contains(parent) {
                        push_lint_error(
                            errors,
                            format!(
                                "main.splash: pixel: fn() must be inside draw_bg +: {{ ... }}, not directly on {parent}."
                            ),
                        );
                    }
                }
                let param_start = i + 4;
                let Some(rel_close) = tokens[param_start..].iter().position(|t| *t == ")") else {
                    i += 1;
                    continue;
                };
                if rel_close > 0 {
                    push_lint_error(
                        errors,
                        "main.splash: pixel: fn(...) takes no parameters in Splash; use pixel: fn() and read self.pos, self.rect_size, and uniform(...) fields.".into(),
                    );
                }
                let body_open = param_start + rel_close + 1;
                if tokens.get(body_open) == Some(&"{") {
                    let mut depth = 1i32;
                    let mut j = body_open + 1;
                    while j < tokens.len() && depth > 0 {
                        match tokens[j] {
                            "{" => depth += 1,
                            "}" => depth -= 1,
                            "fs" | "host" | "ui"
                                if tokens.get(j + 1) == Some(&".")
                                    && tokens.get(j.saturating_sub(1)) != Some(&".") =>
                            {
                                push_lint_error(
                                    errors,
                                    format!(
                                        "main.splash: pixel: fn() runs on the GPU and cannot access script object '{}.*'; pass values through uniform(...) fields on draw_bg.",
                                        tokens[j]
                                    ),
                                );
                            }
                            name if SCRIPT_ONLY_CALLS.contains(&name)
                                && tokens.get(j + 1) == Some(&"(")
                                && tokens.get(j.saturating_sub(1)) != Some(&".") =>
                            {
                                push_lint_error(
                                    errors,
                                    format!(
                                        "main.splash: pixel: fn() runs on the GPU and cannot call script function '{name}()'; pass values through uniform(...) fields on draw_bg or remove the custom shader."
                                    ),
                                );
                            }
                            _ => {}
                        }
                        j += 1;
                    }
                    i = j;
                    continue;
                }
                i += 1;
            }
            _ => i += 1,
        }
    }
}

/// Reject `let <keyword>` / `fn <keyword>` using Splash reserved words
/// (e.g. `let ok = ...`), which otherwise silently corrupt or abort handlers.
fn collect_reserved_bindings(tokens: &[&str], errors: &mut Vec<String>) {
    const RESERVED: &[&str] = &[
        "me", "scope", "self", "nil", "true", "false", "ok", "let", "var", "mut", "fn", "if",
        "elif", "else", "for", "in", "while", "loop", "match", "return", "break", "continue",
        "and", "or", "is", "do", "try", "use",
    ];
    for w in tokens.windows(3) {
        match w {
            ["let", name, "="] | ["fn", name, "("] if RESERVED.contains(name) => {
                push_lint_error(
                    errors,
                    format!(
                        "main.splash: '{name}' is a reserved Splash keyword and cannot be used as a variable or function name; choose another identifier."
                    ),
                );
            }
            _ => {}
        }
    }
}

/// Reject hallucinated widget names from SwiftUI / Flutter / Android / HTML
/// unless the script explicitly defined a local binding with that name.
fn collect_unsupported_widgets(tokens: &[&str], errors: &mut Vec<String>) {
    use std::collections::HashSet;

    const UNSUPPORTED: &[&str] = &[
        "App",
        "Stack",
        "Divider",
        "ProgressBar",
        "IconButton",
        "ToggleButton",
        "ListView",
        "Grid",
        "GridView",
        "ColorPicker",
        "ScrollPair",
        "TabBar",
        "TextField",
        "EditText",
        "AppBar",
        "Scaffold",
        "FloatingActionButton",
        "Spacer",
    ];
    let mut local_defs = HashSet::new();
    for i in 0..tokens.len() {
        match &tokens[i..] {
            ["let" | "fn", name, ..] => {
                local_defs.insert(*name);
            }
            [name, "=", ..]
                if i == 0 || !matches!(tokens[i - 1], "." | ":" | "=" | "!" | "<" | ">") =>
            {
                local_defs.insert(*name);
            }
            _ => {}
        }
    }
    for i in 0..tokens.len() {
        let name = tokens[i];
        if UNSUPPORTED.contains(&name)
            && tokens.get(i + 1) == Some(&"{")
            && (i == 0 || tokens[i - 1] != ".")
            && !local_defs.contains(name)
        {
            let hint = match name {
                "App" => "Use SolidView{width: Fill height: Fill ...} as the single root widget.",
                "Divider" => "Use Hr{height: 1 width: Fill}.",
                "ProgressBar" => "Use Slider{value: 0.5 is_read_only: true} or a nested RoundedView bar.",
                "TabBar" => "Use a View{flow: Right} of styled ButtonFlat widgets.",
                "ListView" => "Use ScrollYView{flow: Down on_render: || { ... }}.",
                "TextField" | "EditText" => "Use TextInput{height: 44 empty_text: \"...\"}.",
                "Spacer" => "Use View{width: Fill height: 1} or spacing: on the parent View.",
                "Stack" => "Use View{flow: Overlay}.",
                _ => "Use supported Splash widgets (View, SolidView, RoundedView, ScrollYView, Label, TextInput, ButtonFlat, GestureView, CheckBox, Slider, Hr).",
            };
            push_lint_error(
                errors,
                format!("main.splash: '{name}' is not a supported Splash widget. {hint}"),
            );
        }
    }
}

/// Catch plain `draw_bg: { ... }` / `draw_text: { ... }` instead of Splash's
/// `+:` override operator (`draw_bg +: { ... }`), which otherwise fails VM
/// validation with an opaque `expected DrawQuad/DrawText, got object` error.
fn collect_draw_override_syntax(code: &str, errors: &mut Vec<String>) {
    const DRAW_BLOCKS: &[&str] = &[
        "draw_bg",
        "draw_text",
        "draw_icon",
        "draw_line",
        "draw_quad",
        "draw_select",
        "draw_cursor",
    ];
    let mut lines = Vec::new();
    for (idx, line) in code.lines().enumerate() {
        let line_tokens = splash_tokens(line);
        let bad = line_tokens.windows(3).enumerate().any(|(i, w)| {
            matches!(w, [name, ":", "{"] if DRAW_BLOCKS.contains(name))
                && (i == 0 || line_tokens[i - 1] != ".")
        });
        if bad {
            lines.push((idx + 1).to_string());
        }
    }
    if !lines.is_empty() {
        let sample = lines.iter().take(6).cloned().collect::<Vec<_>>().join(", ");
        let more = if lines.len() > 6 {
            format!(" (+{} more)", lines.len() - 6)
        } else {
            String::new()
        };
        push_lint_error(
            errors,
            format!(
                "main.splash: use '+:' (not ':') to override Splash draw blocks, e.g. draw_bg +: {{color: ...}} and draw_text +: {{color: ...}} (found plain ':' on line(s) {sample}{more})."
            ),
        );
    }
}

/// Reject JavaScript-style `cond ? a : b` ternary expressions, which Splash
/// does not support (use `if cond { a } else { b }` instead).
fn collect_js_ternary(code: &str, errors: &mut Vec<String>) {
    let mut lines = Vec::new();
    for (idx, line) in code.lines().enumerate() {
        let line_tokens = splash_tokens(line);
        let has_ternary = line_tokens.iter().enumerate().any(|(i, tok)| {
            *tok == "?"
                && (i == 0 || line_tokens[i - 1] != "?")
                && line_tokens
                    .get(i + 1)
                    .is_some_and(|next| !matches!(*next, "?" | "." | ")" | ","))
                && line_tokens[i + 1..].contains(&":")
        });
        if has_ternary {
            lines.push((idx + 1).to_string());
        }
    }
    if !lines.is_empty() {
        let sample = lines.iter().take(6).cloned().collect::<Vec<_>>().join(", ");
        let more = if lines.len() > 6 {
            format!(" (+{} more)", lines.len() - 6)
        } else {
            String::new()
        };
        push_lint_error(
            errors,
            format!(
                "main.splash: Splash does not support the '? :' ternary operator (line(s) {sample}{more}); use 'if cond {{ a }} else {{ b }}' instead."
            ),
        );
    }
}

/// Reject common JS/Rust/Python array and string methods that do not exist in
/// Splash (e.g. `.sort()`, `.insert()`, `.lower()`, `.contains()`), which
/// otherwise pass static eval and blank `on_render` / `load()` at runtime.
fn collect_unsupported_methods(code: &str, errors: &mut Vec<String>) {
    const UNSUPPORTED_ARRAY_METHODS: &[&str] = &[
        "sort", "insert", "filter", "map", "slice", "join", "includes", "indexOf", "splice",
        "reverse",
    ];
    const UNSUPPORTED_STRING_METHODS: &[&str] = &[
        "to_lowercase",
        "to_lower",
        "toLowerCase",
        "lower",
        "to_uppercase",
        "to_upper",
        "toUpperCase",
        "upper",
        "contains",
        "starts_with",
        "ends_with",
    ];
    let mut array_hits = Vec::new();
    let mut string_hits = Vec::new();
    for (idx, line) in code.lines().enumerate() {
        let line_tokens = splash_tokens(line);
        for (i, w) in line_tokens.windows(3).enumerate() {
            let [".", method, "("] = w else { continue };
            if i > 0 && matches!(line_tokens[i - 1], "fs" | "host" | "ui") {
                continue;
            }
            if UNSUPPORTED_ARRAY_METHODS.contains(&method) {
                let entry = format!(".{method}() (line {})", idx + 1);
                if !array_hits.contains(&entry) {
                    array_hits.push(entry);
                }
            } else if UNSUPPORTED_STRING_METHODS.contains(&method) {
                let entry = format!(".{method}() (line {})", idx + 1);
                if !string_hits.contains(&entry) {
                    string_hits.push(entry);
                }
            }
        }
    }
    if !array_hits.is_empty() {
        let sample = array_hits.iter().take(4).cloned().collect::<Vec<_>>().join(", ");
        push_lint_error(
            errors,
            format!(
                "main.splash: unsupported Splash array method(s): {sample}. Splash arrays only support push, pop, clear, len, remove(i), retain(fn); use a for-loop (e.g. swap loop for sorting)."
            ),
        );
    }
    if !string_hits.is_empty() {
        let sample = string_hits.iter().take(4).cloned().collect::<Vec<_>>().join(", ");
        push_lint_error(
            errors,
            format!(
                "main.splash: unsupported Splash string method(s): {sample}. Splash strings have no case-conversion or .contains(); use s.search(pat) >= 0 or regex(pat, \"i\").test(s)."
            ),
        );
    }
}

/// Reject nonexistent `theme.font*` names (e.g. `theme.font{...}` or
/// `theme.font_med{...}`), guiding directly to `theme.font_regular` / `theme.font_bold`.
fn collect_invalid_theme_fonts(code: &str, errors: &mut Vec<String>) {
    const INVALID_FONTS: &[&str] = &[
        "font",
        "font_med",
        "font_medium",
        "font_semibold",
        "font_light",
        "font_thin",
        "font_black",
    ];
    let mut hits = Vec::new();
    for (idx, line) in code.lines().enumerate() {
        let line_tokens = splash_tokens(line);
        for w in line_tokens.windows(4) {
            if let ["theme", ".", name, "{"] = w {
                if INVALID_FONTS.contains(&name) {
                    let entry = format!("theme.{name} (line {})", idx + 1);
                    if !hits.contains(&entry) {
                        hits.push(entry);
                    }
                }
            }
        }
    }
    if !hits.is_empty() {
        let sample = hits.iter().take(4).cloned().collect::<Vec<_>>().join(", ");
        push_lint_error(
            errors,
            format!(
                "main.splash: invalid font style {sample}; use theme.font_regular{{font_size: ...}} or theme.font_bold{{font_size: ...}}."
            ),
        );
    }
}

/// Catch JavaScript `${expr}` interpolation inside Splash double-quoted string
/// literals, which otherwise renders literal `${...}` text on screen.
fn collect_js_template_strings(source: &str, errors: &mut Vec<String>) {
    let bytes = source.as_bytes();
    let mut i = 0;
    let mut line = 1usize;
    let mut hits = Vec::new();
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                if bytes[i] == b'\n' {
                    line += 1;
                }
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            continue;
        }
        if b == b'"' {
            let start_line = line;
            i += 1;
            let mut saw_dollar_brace = false;
            let mut found = false;
            while i < bytes.len() {
                let c = bytes[i];
                if c == b'\\' && i + 1 < bytes.len() {
                    if bytes[i + 1] == b'\n' {
                        line += 1;
                    }
                    i += 2;
                    continue;
                }
                if c == b'\n' {
                    line += 1;
                } else if c == b'"' {
                    i += 1;
                    break;
                } else if c == b'$' && i + 1 < bytes.len() && bytes[i + 1] == b'{' {
                    saw_dollar_brace = true;
                } else if c == b'}' && saw_dollar_brace {
                    found = true;
                }
                i += 1;
            }
            if found {
                let entry = start_line.to_string();
                if !hits.contains(&entry) {
                    hits.push(entry);
                }
            }
            continue;
        }
        if b == b'\n' {
            line += 1;
        }
        i += 1;
    }
    if !hits.is_empty() {
        let sample = hits.iter().take(6).cloned().collect::<Vec<_>>().join(", ");
        push_lint_error(
            errors,
            format!(
                "main.splash: Splash strings do not interpolate '${{...}}' (line(s) {sample}); use string concatenation like \"\" + count + \" items\"."
            ),
        );
    }
}

/// Reject scripts that contain only declarations and no root widget constructor.
fn lint_has_root_widget(tokens: &[&str]) -> Result<(), String> {
    let has_widget = tokens.windows(2).any(|w| {
        w[1] == "{" && w[0].starts_with(|c: char| c.is_ascii_uppercase())
    });
    if !has_widget {
        return Err(
            "main.splash: missing root widget (add a root SolidView{...} or View{...} after your declarations).".into(),
        );
    }
    Ok(())
}

/// Catch `ui.<id>.<member>` calls targeting a widget ID that was never declared
/// with `<id> :=` anywhere in `main.splash`.
fn collect_ui_targets(tokens: &[&str], errors: &mut Vec<String>) {
    use std::collections::BTreeSet;

    if !tokens.contains(&"ui") {
        return;
    }
    if tokens.windows(2).any(|w| matches!(w, ["let" | "fn", "ui"])) {
        return;
    }
    let mut declared = BTreeSet::new();
    let mut bad_ui_decls = BTreeSet::new();
    declared.insert("root");
    for i in 0..tokens.len() {
        if let ["ui", ".", id, ":", "=", ..] = &tokens[i..] {
            if (i == 0 || tokens[i - 1] != ".")
                && id.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
            {
                bad_ui_decls.insert(*id);
                push_lint_error(
                    errors,
                    format!(
                        "main.splash: declare widget IDs as `{id} := Widget{{...}}`, not `ui.{id} := ...`."
                    ),
                );
                continue;
            }
        }
        if let [id, ":", "=", ..] = &tokens[i..] {
            if (i < 2 || !matches!(&tokens[i - 2..i], ["ui", "."]))
                && id.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
            {
                declared.insert(*id);
            }
        }
    }
    for i in 0..tokens.len() {
        if let ["ui", ".", id, ".", ..] = &tokens[i..] {
            if i > 0 && tokens[i - 1] == "." {
                continue;
            }
            if !declared.contains(id) && !bad_ui_decls.contains(id) {
                let known: Vec<&str> = declared.iter().copied().filter(|k| *k != "root").take(12).collect();
                let list = if known.is_empty() {
                    "none declared yet".to_string()
                } else {
                    known.join(", ")
                };
                push_lint_error(
                    errors,
                    format!(
                        "main.splash: ui.{id} references an undeclared widget ID (declared IDs: {list}). Declare `{id} := Widget{{...}}` inside the root widget tree (not at top level and not via `id:`) or fix the ID spelling."
                    ),
                );
            }
        }
    }
}

/// Catch three complex-app runtime/layout traps before preview open:
/// 1. `ScrollYView{height: Fill}` inside a `height: Fit` ancestor (collapses to 0px).
/// 2. Mutated-state `if` branches directly inside a static widget outside `on_render`
///    (only evaluates once at startup; switching tabs never redraws).
/// 3. `ui.<id>.render()` targeting a widget declared inside an `if`/`elif`/`else` branch
///    (crashes with `widget '<id>' not found in tree` whenever that branch is inactive).
fn collect_conditional_and_scroll_traps(tokens: &[&str], errors: &mut Vec<String>) {
    use std::collections::HashSet;

    const WIDGETS: &[&str] = &[
        "View",
        "SolidView",
        "RoundedView",
        "ScrollYView",
        "ScrollXView",
        "ScrollXYView",
        "GestureView",
        "Label",
        "LinkLabel",
        "Button",
        "ButtonFlat",
        "ButtonFlatter",
        "TextInput",
        "CheckBox",
        "Slider",
        "Hr",
    ];
    let shadowed_ui = tokens.windows(2).any(|w| matches!(w, ["let" | "fn", "ui"]));

    // Collect top-level `let` bindings that are mutated somewhere in the script.
    let mut top_lets = HashSet::new();
    let mut depth = 0i32;
    for i in 0..tokens.len() {
        match tokens[i] {
            "{" => depth += 1,
            "}" => depth = (depth - 1).max(0),
            "let" if depth == 0 => {
                if let Some(name) = tokens.get(i + 1) {
                    top_lets.insert(*name);
                }
            }
            _ => {}
        }
    }
    let mut mutated_lets = HashSet::new();
    for i in 0..tokens.len() {
        let name = tokens[i];
        if !top_lets.contains(name) {
            continue;
        }
        let prev = i.checked_sub(1).map(|k| tokens[k]);
        if matches!(prev, Some("let" | "." | ":" | "=" | "!" | "<" | ">")) {
            continue;
        }
        let assigned = match &tokens[i + 1..] {
            ["=", next, ..] if *next != "=" => true,
            ["+" | "-" | "*" | "/", "=", ..] => true,
            _ => false,
        };
        if assigned {
            mutated_lets.insert(name);
        }
    }

    enum Frame<'a> {
        Widget {
            kind: &'a str,
            height_fit: bool,
            has_fill_scroll_child: bool,
        },
        OnRender,
        FnOrClosure,
        Conditional {
            is_stmt: bool,
            outside_render: bool,
            cond_mutated_var: Option<&'a str>,
            has_widget_child: bool,
        },
        Other,
    }

    let is_on_render_open = |brace_idx: usize| -> bool {
        if brace_idx < 4 || tokens[brace_idx - 1] != "|" {
            return false;
        }
        let mut k = brace_idx - 2;
        while k > 0 && tokens[k] != "|" && !matches!(tokens[k], "{" | "}" | ";") {
            k -= 1;
        }
        tokens[k] == "|" && k >= 2 && tokens[k - 1] == ":" && tokens[k - 2] == "on_render"
    };

    let is_fn_or_closure_open = |brace_idx: usize| -> bool {
        if brace_idx == 0 {
            return false;
        }
        if tokens[brace_idx - 1] == "|" {
            return true;
        }
        if tokens[brace_idx - 1] == ")" {
            let mut paren = 1i32;
            let mut k = brace_idx - 1;
            while k > 0 && paren > 0 {
                k -= 1;
                match tokens[k] {
                    ")" => paren += 1,
                    "(" => paren -= 1,
                    _ => {}
                }
            }
            if paren == 0 {
                if k >= 1 && tokens[k - 1] == "fn" {
                    return true;
                }
                if k >= 2 && tokens[k - 2] == "fn" {
                    return true;
                }
            }
        }
        false
    };

    let find_conditional_kw = |brace_idx: usize| -> Option<usize> {
        let mut paren = 0i32;
        let mut bracket = 0i32;
        let mut k = brace_idx;
        while k > 0 {
            k -= 1;
            match tokens[k] {
                ")" => paren += 1,
                "(" => {
                    if paren == 0 {
                        return None;
                    }
                    paren -= 1;
                }
                "]" => bracket += 1,
                "[" => {
                    if bracket == 0 {
                        return None;
                    }
                    bracket -= 1;
                }
                "{" | "}" | ";" if paren == 0 && bracket == 0 => return None,
                "if" | "elif" if paren == 0 && bracket == 0 => return Some(k),
                "for" | "while" | "fn" | "match" if paren == 0 && bracket == 0 => return None,
                _ => {}
            }
        }
        None
    };

    let mut frames: Vec<Frame<'_>> = Vec::new();
    let mut conditional_widget_ids = HashSet::new();
    let mut last_cond_stmt = false;
    let mut last_cond_outside_render = false;

    for i in 0..tokens.len() {
        match tokens[i] {
            "{" => {
                let in_render_or_fn = frames
                    .iter()
                    .any(|f| matches!(f, Frame::OnRender | Frame::FnOrClosure));
                let in_widget = frames.iter().any(|f| matches!(f, Frame::Widget { .. }));
                if is_on_render_open(i) {
                    frames.push(Frame::OnRender);
                } else if is_fn_or_closure_open(i) {
                    frames.push(Frame::FnOrClosure);
                } else if i > 0 && tokens[i - 1] == "else" {
                    frames.push(Frame::Conditional {
                        is_stmt: last_cond_stmt,
                        outside_render: last_cond_outside_render,
                        cond_mutated_var: None,
                        has_widget_child: false,
                    });
                } else if let Some(kw_idx) = find_conditional_kw(i) {
                    let prev = kw_idx.checked_sub(1).map(|k| tokens[k]);
                    let (is_stmt, outside_render) = if prev == Some("else") {
                        (last_cond_stmt, last_cond_outside_render)
                    } else {
                        let stmt = !matches!(
                            prev,
                            Some(
                                ":" | "="
                                    | "+"
                                    | "-"
                                    | "*"
                                    | "/"
                                    | "%"
                                    | ","
                                    | "("
                                    | "["
                                    | "return"
                                    | "?"
                                    | "&"
                                    | "|"
                                    | "!"
                            )
                        );
                        (stmt, stmt && !in_render_or_fn && in_widget)
                    };
                    let cond_mutated_var = if outside_render {
                        (kw_idx + 1..i).find_map(|k| {
                            let tok = tokens[k];
                            (mutated_lets.contains(tok)
                                && (k == 0 || tokens[k - 1] != "."))
                            .then_some(tok)
                        })
                    } else {
                        None
                    };
                    frames.push(Frame::Conditional {
                        is_stmt,
                        outside_render,
                        cond_mutated_var,
                        has_widget_child: false,
                    });
                } else if i > 0
                    && WIDGETS.contains(&tokens[i - 1])
                    && (i < 2 || tokens[i - 2] != ".")
                {
                    let kind = tokens[i - 1];
                    for f in frames.iter_mut().rev() {
                        match f {
                            Frame::Conditional {
                                has_widget_child, ..
                            } => {
                                *has_widget_child = true;
                                break;
                            }
                            Frame::OnRender | Frame::FnOrClosure => break,
                            _ => {}
                        }
                    }
                    if let [.., id, ":", "=", _] = &tokens[..i] {
                        let is_ui_prefixed =
                            i >= 5 && matches!(&tokens[i - 5..i - 3], ["ui", "."]);
                        if !is_ui_prefixed
                            && frames
                                .iter()
                                .any(|f| matches!(f, Frame::Conditional { is_stmt: true, .. }))
                        {
                            conditional_widget_ids.insert(*id);
                        }
                    }
                    frames.push(Frame::Widget {
                        kind,
                        height_fit: false,
                        has_fill_scroll_child: false,
                    });
                } else {
                    frames.push(Frame::Other);
                }
            }
            "}" => {
                if let Some(frame) = frames.pop() {
                    match frame {
                        Frame::Widget {
                            kind,
                            height_fit: true,
                            has_fill_scroll_child: true,
                        } => {
                            push_lint_error(
                                errors,
                                format!(
                                    "main.splash: ScrollYView with height: Fill is inside a {kind} with height: Fit, which collapses the scroll list to 0 height. Change the enclosing {kind} to height: Fill (or use one outer `body := ScrollYView{{width: Fill height: Fill on_render: || {{ ... }}}}`)."
                                ),
                            );
                            last_cond_stmt = false;
                            last_cond_outside_render = false;
                        }
                        Frame::Conditional {
                            is_stmt,
                            outside_render,
                            cond_mutated_var,
                            has_widget_child,
                        } => {
                            if outside_render && has_widget_child {
                                if let Some(var) = cond_mutated_var {
                                    push_lint_error(
                                        errors,
                                        format!(
                                            "main.splash: `if {var} ...` directly inside a static widget only runs once at startup and will never update when `{var}` changes. Move the conditional pages inside an `on_render: || {{ ... }}` container (e.g. `body := ScrollYView{{width: Fill height: Fill flow: Down on_render: || {{ ... }}}}`) and call `ui.body.render()` after changing `{var}`."
                                        ),
                                    );
                                }
                            }
                            last_cond_stmt = is_stmt;
                            last_cond_outside_render = outside_render;
                        }
                        _ => {
                            last_cond_stmt = false;
                            last_cond_outside_render = false;
                        }
                    }
                }
            }
            "height" if (i == 0 || tokens[i - 1] != ".") => {
                if let ["height", ":", "Fit", ..] = &tokens[i..] {
                    if let Some(Frame::Widget { height_fit, .. }) = frames.last_mut() {
                        *height_fit = true;
                    }
                } else if let ["height", ":", "Fill", ..] = &tokens[i..] {
                    let is_scroll = matches!(
                        frames.last(),
                        Some(Frame::Widget {
                            kind: "ScrollYView" | "ScrollXYView",
                            ..
                        })
                    );
                    if is_scroll {
                        let parent_end = frames.len().saturating_sub(1);
                        for ancestor in frames[..parent_end].iter_mut().rev() {
                            match ancestor {
                                Frame::FnOrClosure => break,
                                Frame::Widget {
                                    kind: "ScrollYView" | "ScrollXYView",
                                    ..
                                } => break,
                                Frame::Widget {
                                    has_fill_scroll_child,
                                    ..
                                } => {
                                    *has_fill_scroll_child = true;
                                }
                                _ => {}
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }

    if !shadowed_ui && !conditional_widget_ids.is_empty() {
        for i in 0..tokens.len() {
            if let ["ui", ".", id, ".", "render", "(", ")", ..] = &tokens[i..] {
                if (i == 0 || tokens[i - 1] != ".") && conditional_widget_ids.contains(id) {
                    push_lint_error(
                        errors,
                        format!(
                            "main.splash: ui.{id}.render() fails with 'widget not found' whenever its if/else branch is inactive. Put conditional screens inside one always-present `body := ScrollYView{{width: Fill height: Fill on_render: || {{ ... }}}}` and call `ui.body.render()` instead."
                        ),
                    );
                }
            }
        }
    }
}

/// Catch `ui.<id>.<member>` calls executed synchronously at top level, during
/// static widget construction, or directly inside `on_render: || { ... }`
/// (outside nested event handlers like `on_click` / `on_tap` / `on_change` or
/// `fn` bodies). Because `ui` is injected only after Frame-1 body evaluation,
/// calling `ui.*` inside `on_render` triggers a `StackError` that discards the
/// rendered widget subtree.
fn collect_ui_calls_outside_handlers(tokens: &[&str], errors: &mut Vec<String>) {
    if !tokens.contains(&"ui") {
        return;
    }
    if tokens.windows(2).any(|w| matches!(w, ["let" | "fn", "ui"])) {
        return;
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum UiScope {
        OnRender,
        DeferredHandler,
        Other,
    }

    struct FrameState {
        scope: UiScope,
        unbraced_closure_paren: Option<usize>,
        paren_depth: usize,
    }

    let is_on_render_open = |brace_idx: usize| -> bool {
        if brace_idx < 4 || tokens[brace_idx - 1] != "|" {
            return false;
        }
        let mut k = brace_idx - 2;
        while k > 0 && tokens[k] != "|" && !matches!(tokens[k], "{" | "}" | ";") {
            k -= 1;
        }
        tokens[k] == "|" && k >= 2 && tokens[k - 1] == ":" && tokens[k - 2] == "on_render"
    };

    let is_fn_open = |brace_idx: usize| -> bool {
        if brace_idx < 3 || tokens[brace_idx - 1] != ")" {
            return false;
        }
        let mut paren = 1i32;
        let mut k = brace_idx - 1;
        while k > 0 && paren > 0 {
            k -= 1;
            match tokens[k] {
                ")" => paren += 1,
                "(" => paren -= 1,
                _ => {}
            }
        }
        paren == 0
            && ((k >= 1 && tokens[k - 1] == "fn") || (k >= 2 && tokens[k - 2] == "fn"))
    };

    // Detect `||` or `|a, b|` closure headers (distinct from logical OR `a || b`).
    // Returns the index of the closing `|` when `start` begins a closure header.
    let closure_header_end = |start: usize| -> Option<usize> {
        if tokens.get(start) != Some(&"|") {
            return None;
        }
        let prev = start.checked_sub(1).map(|k| tokens[k]);
        if !matches!(prev, Some(":" | "," | "(" | "=" | "return")) {
            return None;
        }
        if tokens.get(start + 1) == Some(&"|") {
            return Some(start + 1);
        }
        let mut k = start + 1;
        while k < tokens.len() && k <= start + 16 {
            let t = tokens[k];
            if t == "|" {
                return Some(k);
            }
            if t != "," && !t.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                return None;
            }
            k += 1;
        }
        None
    };

    let mut stack = vec![FrameState {
        scope: UiScope::Other,
        unbraced_closure_paren: None,
        paren_depth: 0,
    }];

    let mut i = 0;
    while i < tokens.len() {
        let tok = tokens[i];

        if let Some(end_pipe) = closure_header_end(i) {
            let is_on_render = i >= 2 && tokens[i - 1] == ":" && tokens[i - 2] == "on_render";
            if !is_on_render && tokens.get(end_pipe + 1) != Some(&"{") {
                if let Some(top) = stack.last_mut() {
                    top.unbraced_closure_paren = Some(top.paren_depth);
                }
            }
            i = end_pipe + 1;
            continue;
        }

        match tok {
            "(" => {
                if let Some(top) = stack.last_mut() {
                    top.paren_depth += 1;
                }
            }
            ")" => {
                if let Some(top) = stack.last_mut() {
                    top.paren_depth = top.paren_depth.saturating_sub(1);
                    if let Some(min_depth) = top.unbraced_closure_paren {
                        if top.paren_depth < min_depth {
                            top.unbraced_closure_paren = None;
                        }
                    }
                }
            }
            ";" => {
                if let Some(top) = stack.last_mut() {
                    top.unbraced_closure_paren = None;
                }
            }
            "{" => {
                let in_unbraced = stack
                    .last()
                    .is_some_and(|top| top.unbraced_closure_paren.is_some());
                let is_upper_widget = i > 0
                    && tokens[i - 1]
                        .chars()
                        .next()
                        .is_some_and(|c| c.is_ascii_uppercase())
                    && (i < 2 || tokens[i - 2] != ".");
                if is_upper_widget {
                    if let Some(top) = stack.last_mut() {
                        top.unbraced_closure_paren = None;
                    }
                }
                let scope = if is_on_render_open(i) {
                    UiScope::OnRender
                } else if is_fn_open(i)
                    || (i > 0 && tokens[i - 1] == "|")
                    || (in_unbraced && !is_upper_widget)
                {
                    UiScope::DeferredHandler
                } else {
                    UiScope::Other
                };
                stack.push(FrameState {
                    scope,
                    unbraced_closure_paren: None,
                    paren_depth: 0,
                });
            }
            "}" => {
                if stack.len() > 1 {
                    stack.pop();
                }
            }
            "ui" if matches!(&tokens[i..], ["ui", ".", _, ".", _, ..])
                && (i == 0 || tokens[i - 1] != ".") =>
            {
                let id = tokens[i + 2];
                let member = tokens[i + 4];
                let in_unbraced = stack
                    .last()
                    .is_some_and(|top| top.unbraced_closure_paren.is_some());
                if !in_unbraced {
                    let nearest = stack.iter().rev().find_map(|f| match f.scope {
                        UiScope::Other => None,
                        s => Some(s),
                    });
                    match nearest {
                        Some(UiScope::DeferredHandler) => {}
                        Some(UiScope::OnRender) => {
                            push_lint_error(
                                errors,
                                format!(
                                    "main.splash: ui.{id}.{member} cannot run directly inside on_render: || {{ ... }} (Frame-1 evaluation runs before `ui` is bound and discards the rendered view). Store values in top-level `let` state updated by `on_change` / `on_return` / `on_click` handlers and read that state in `on_render`."
                                ),
                            );
                        }
                        None => {
                            push_lint_error(
                                errors,
                                format!(
                                    "main.splash: ui.{id}.{member} cannot run at top level or directly inside widget construction because `ui` is bound only after initial body eval. Move `ui.*` calls into a `fn` or an event/timer handler (`on_click`, `on_change`, `start_timeout`)."
                                ),
                            );
                        }
                        Some(UiScope::Other) => {}
                    }
                }
            }
            _ => {
                // A new widget property (`prop:` or `prop +:`) at the closure's
                // paren depth ends an unbraced callback expression like
                // `ButtonFlat{on_click: || add() text: ui.other.text()}`.
                if let Some(top) = stack.last_mut() {
                    if let Some(min_depth) = top.unbraced_closure_paren {
                        if top.paren_depth == min_depth
                            && tok.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
                            && matches!(&tokens[i + 1..], [":", ..] | ["+", ":", ..])
                            && !matches!(&tokens[i + 1..], [":", "=", ..])
                        {
                            top.unbraced_closure_paren = None;
                        }
                    }
                }
            }
        }
        i += 1;
    }
}

fn stage_snapshot(
    scope: &Workspace,
    relative: &str,
    owner: Owner,
    tag: DevTag,
) -> Result<Arc<Bundle>, String> {
    stage_snapshot_inner(scope, relative, owner, tag, true)
}

fn stage_snapshot_inner(
    scope: &Workspace,
    relative: &str,
    owner: Owner,
    tag: DevTag,
    check_render_targets: bool,
) -> Result<Arc<Bundle>, String> {
    let snapshots = private_child(&base()?, "bundles")?;
    let root = snapshots.join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir(&root).map_err(|e| e.to_string())?;
    let result = (|| {
        scope.copy_bundle(relative, &root, MAX_FILES, MAX_BYTES, MAX_FILE_BYTES)?;
        admit_snapshot_inner(root.clone(), owner, tag, None, check_render_targets)
    })();
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&root);
    }
    result.map(Arc::new)
}
fn admit_snapshot(
    root: PathBuf,
    owner: Owner,
    tag: DevTag,
    expected: Option<(&str, &str)>,
) -> Result<Bundle, String> {
    let check_render_targets = expected.is_none();
    admit_snapshot_inner(root, owner, tag, expected, check_render_targets)
}
fn admit_snapshot_inner(
    root: PathBuf,
    owner: Owner,
    tag: DevTag,
    expected: Option<(&str, &str)>,
    check_render_targets: bool,
) -> Result<Bundle, String> {
    let manifest_path = root.join("manifest.json");
    // The first thing an agent gets wrong is the shape of a bundle: say what
    // one is, not only what was not found.
    let text = std::fs::read_to_string(&manifest_path).map_err(|e| {
        format!("manifest.json: {e}. A bundle is a folder in your workspace holding manifest.json and main.splash; pass that folder as bundle_path")
    })?;
    if text.len() > 64 * 1024 {
        return Err("manifest exceeds 64 KiB".into());
    }
    let mut raw: Value = serde_json::from_str(&text).map_err(|e| format!("manifest.json: {e}"))?;
    if raw
        .pointer("/integrity/signature")
        .is_some_and(|s| !s.is_null())
    {
        return Err(
            "developer bundles must be unsigned; Studio never impersonates a publisher".into(),
        );
    }
    let digest = octosense_app_policy::digest_dir(&root)?;
    if let Some((wanted_digest, wanted_manifest)) = expected {
        if digest != wanted_digest || text != wanted_manifest {
            return Err("installed developer bundle changed after admission".into());
        }
    } else {
        if !raw.is_object() {
            return Err("manifest must be an object".into());
        }
        if raw.get("integrity").is_none() {
            raw["integrity"] = json!({});
        }
        if !raw["integrity"].is_object() {
            return Err("integrity must be an object".into());
        }
        raw["integrity"]["bundle_blake3"] = json!(digest);
    }
    let text = if expected.is_some() {
        text
    } else {
        serde_json::to_string_pretty(&raw).map_err(|e| e.to_string())?
    };
    let manifest = AppManifest::parse(&text)?;
    valid_id(&manifest.id)?;
    if manifest.capabilities.iter().any(|c| c != "storage")
        || !manifest.network.hosts.is_empty()
        || manifest.agent.is_some()
        || manifest.storage.accounts
    {
        return Err("this Studio release accepts offline, storage-only script apps without accounts or agents".into());
    }
    if raw
        .get("components")
        .is_some_and(|c| !c.as_array().is_some_and(|a| a.is_empty()))
    {
        return Err("this Studio release accepts no WebAssembly components".into());
    }
    let policy = octosense_app_policy::admit_and_resolve_dir(
        &text,
        &digest,
        &HostLimits::default()
            .with_require_signature(false)
            .with_max_storage_bytes(1024 * 1024)
            .with_max_instruction_budget(5_000_000)
            .with_max_memory_bytes(16 * 1024 * 1024),
        &RefuseAllSignatures,
    )?;
    if manifest.name.chars().count() > 64 {
        return Err("the app's name is at most 64 characters".into());
    }
    let source =
        octosense_app_policy::script_source(&root, "").ok_or("bundle needs main.splash")??;
    if source.is_empty() || source.len() > MAX_SOURCE_BYTES {
        return Err("main.splash must be nonempty and at most 64 KiB".into());
    }
    // `script_source` has resolved `{{assets}}` already, so that route is
    // read from the file as written. This scan is a lint: Splash builds
    // strings at runtime, and the offline guarantee is the isolate itself,
    // which runs with no network hosts and no host capabilities.
    let written = std::fs::read_to_string(root.join("main.splash"))
        .map_err(|e| format!("main.splash: {e}"))?;
    if written.contains("{{assets}}") || source.contains("http_resource(") || source.contains("://") {
        return Err("this Studio release accepts offline, resource-free script screens: no {{assets}}, http_resource( or URL in main.splash; local launcher artwork may still ship in the bundle".into());
    }
    // Only new submissions need the redraw check. An unchanged install still
    // has to pass the receipt, offline policy and original syntax checks.
    lint_splash_source(&written, check_render_targets)?;
    if expected.is_none() {
        std::fs::write(&manifest_path, &text).map_err(|e| e.to_string())?;
    }
    Ok(Bundle {
        id: manifest.id,
        name: manifest.name,
        version: manifest.version,
        digest,
        root,
        source,
        policy,
        owner,
        dev_tag: tag,
        retained: std::sync::atomic::AtomicBool::new(expected.is_some()),
    })
}

fn scrub_splash(source: &str) -> Result<String, String> {
    // Strip comments and string literal contents while preserving newlines and
    // punctuation so line numbers and brace depth remain exact.
    let mut code = String::with_capacity(source.len());
    let bytes = source.as_bytes();
    let mut i = 0;
    let mut open_lines: Vec<usize> = Vec::new();
    let mut line: usize = 1;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            code.push(' '); // Keep identifiers on either side separate.
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                if bytes[i] == b'\n' {
                    line += 1;
                    code.push('\n');
                }
                i += 1;
            }
            if i + 1 < bytes.len() {
                i += 2;
            } else {
                return Err("main.splash: unterminated /* block comment".into());
            }
            continue;
        }
        if b == b'"' {
            code.push('"');
            i += 1;
            let mut closed = false;
            while i < bytes.len() {
                let c = bytes[i];
                if c == b'\\' && i + 1 < bytes.len() {
                    if bytes[i + 1] == b'\n' {
                        line += 1;
                        code.push('\n');
                    }
                    i += 2;
                    continue;
                }
                if c == b'\n' {
                    line += 1;
                    code.push('\n');
                }
                i += 1;
                if c == b'"' {
                    closed = true;
                    break;
                }
            }
            if !closed {
                return Err(format!("main.splash: unterminated string literal near line {line}"));
            }
            code.push('"');
            continue;
        }
        if b == b'\n' {
            line += 1;
        } else if b == b'{' {
            open_lines.push(line);
        } else if b == b'}' {
            if open_lines.pop().is_none() {
                return Err(unexpected_closing_brace(&code, line));
            }
        }
        code.push(b as char);
        i += 1;
    }
    if !open_lines.is_empty() {
        let missing = open_lines.len();
        let sites: Vec<String> = open_lines
            .iter()
            .rev()
            .take(4)
            .map(|l| format!("line {l}"))
            .collect();
        return Err(format!(
            "main.splash: unclosed '{{' (missing {missing} closing '}}', innermost unclosed '{{' at {})",
            sites.join(", ")
        ));
    }

    Ok(code)
}

// Indentation is only a repair hint after a syntax error. A one-line
// View with a flow and a more deeply indented widget immediately below
// often closed too soon. A previous repair may have removed its later '}'.
fn unexpected_closing_brace(code: &str, line: usize) -> String {
    let mut message = format!("main.splash: unexpected closing '}}' on line {line}");
    let mut lines = code.lines().enumerate().filter(|(_, s)| !s.trim().is_empty()).peekable();
    let mut suspects = Vec::new();
    while let Some((i, raw)) = lines.next() {
        let Some((_, child)) = lines.peek() else { break };
        if premature_container_line(raw, child).is_none() {
            continue;
        }
        suspects.push(format!("line {}", i + 1));
        if suspects.len() == MAX_BATCHED_LINT_ERRORS {
            break;
        }
    }
    if !suspects.is_empty() {
        message.push_str(&format!(
            "\nCheck for a View that may close before its indented children ({}).", suspects.join(", ")
        ));
    }
    message
}

/// Fast static pre-eval lint on `main.splash` so common non-Splash syntax
/// mistakes and GLSL shader-variable errors fail immediately at
/// `studio.bundle_check` with an actionable error instead of rendering an
/// empty screen or failing fragment shader compilation at preview time.
fn lint_splash_source(source: &str, check_render_targets: bool) -> Result<(), String> {
    let code = scrub_splash(source)?;
    // Reject obvious SwiftUI / JS / HTML hallucinations before GPU eval.
    for (idx, raw_line) in code.lines().enumerate() {
        let trimmed = raw_line.trim_start();
        for keyword in ["import ", "export ", "struct ", "function ", "class "] {
            if trimmed.starts_with(keyword) {
                return Err(format!(
                    "main.splash:{}: '{}' is not valid Splash syntax; see the app-studio skill's reference.md",
                    idx + 1,
                    keyword.trim()
                ));
            }
        }
        for bad in ["VStack", "HStack", "ZStack", ".padding(", ".frame(", "<!DOCTYPE", "<div"] {
            if raw_line.contains(bad) {
                return Err(format!(
                    "main.splash:{}: '{}' is not Splash (use View/SolidView/RoundedView with flow/padding properties); see reference.md",
                    idx + 1,
                    bad
                ));
            }
        }
    }

    // Inside GLSL `pixel: fn(...) { ... }` shader bodies, direct references to
    // Splash script variables (not bound via `uniform(...)` on `self.*`) fail
    // fragment shader compilation with `Undeclared variable`.
    let mut scan = code.as_str();
    while let Some(pos) = scan.find("pixel:") {
        let after = scan[pos + "pixel:".len()..].trim_start();
        if let Some(after_fn) = after.strip_prefix("fn") {
            let after_fn = after_fn.trim_start();
            if after_fn.starts_with('(') {
                if let Some(body_start) = after_fn.find('{') {
                    let body = &after_fn[body_start + 1..];
                    let mut d = 1i32;
                    let mut end = body.len();
                    for (idx, ch) in body.char_indices() {
                        match ch {
                            '{' => d += 1,
                            '}' => {
                                d -= 1;
                                if d == 0 {
                                    end = idx;
                                    break;
                                }
                            }
                            _ => {}
                        }
                    }
                    let shader_body = &body[..end];
                    for forbidden in ["ui_apple", "ui_light", "ui_dark", "ui_desk", "ui_mac", "theme"] {
                        if has_bare_ident(shader_body, forbidden) {
                            return Err(format!(
                                "main.splash: pixel: fn() shader references Splash script variable '{forbidden}' directly (causes GLSL Undeclared variable); hoist it to a uniform(...) field on draw_bg and read self.<field>, or use RoundedView/SolidView"
                            ));
                        }
                    }
                }
            }
        }
        scan = &scan[pos + "pixel:".len()..];
    }
    if check_render_targets {
        lint_render_targets(&code)?;
    }
    Ok(())
}

fn splash_tokens(mut code: &str) -> Vec<&str> {
    let mut tokens = Vec::new();
    while let Some(first) = code.trim_start().chars().next() {
        code = code.trim_start();
        let end = code.find(|c: char| !c.is_alphanumeric() && c != '_').unwrap_or(code.len());
        let (token, rest) = code.split_at(end.max(first.len_utf8()));
        tokens.push(token);
        code = rest;
    }

    tokens
}

/// Recognize only a single direct start_timeout(delay, || load()) callback.
fn deferred_loader<'a>(tokens: &'a [&'a str]) -> Option<(&'a str, &'a [&'a str])> {
    let mut timers = tokens.iter().enumerate().filter(|(_, t)| **t == "start_timeout");
    let (i, _) = timers.next()?;
    if timers.next().is_some() {
        return None;
    }
    let comma = tokens[i..].iter().position(|t| matches!(*t, "," | ")"))?;
    let [",", "|", "|", load, "(", ")", ")", ..] = &tokens[i + comma..] else {
        return None;
    };
    let start = tokens.windows(5).position(|w| w == ["fn", load, "(", ")", "{"])?;
    let body = &tokens[start + 5..];
    let mut depth = 1;
    let end = body.iter().position(|t| {
        match *t {
            "{" => depth += 1,
            "}" => depth -= 1,
            _ => {}
        }
        depth == 0
    })?;
    Some((load, &body[..end]))
}

/// A named label's initial text is evaluated before a deferred load. Catch the
/// simple generated pattern where a timer only restores JSON fields and a
/// separate handler already has the setter needed to show the restored value.
/// Leave indirect callbacks, helper calls and other UI updates to the runtime.
fn lint_deferred_restore(source: &str) -> Result<(), String> {
    use std::collections::{HashMap, HashSet};

    if !source.contains("parse_json") || !source.contains("set_text") {
        return Ok(());
    }
    let code = scrub_splash(source)?;
    let tokens = splash_tokens(&code);
    let Some((load, body)) = deferred_loader(&tokens) else { return Ok(()) };
    if body.contains(&"ui") || body.windows(2).any(|w| {
        w[1] == "(" && !matches!(w[0], "exists" | "read" | "parse_json")
    }) {
        return Ok(());
    }
    let Some(saved) = body.windows(14).find_map(|w| match w {
        ["let", name, "=", "fs", ".", "read", "(", "\"", "\"", ")", ".", "parse_json", "(", ")"] => Some(*name),
        _ => None,
    }) else { return Ok(()) };
    let restored: HashSet<_> = body.windows(6).filter_map(|w| match w {
        [before, var, "=", object, ".", _] if *object == saved && !matches!(*before, "let" | ".") => Some(*var),
        _ => None,
    }).collect();
    if restored.is_empty() {
        return Ok(());
    }
    let mut labels = HashMap::new();
    let mut setters = Vec::new();
    for i in 0..tokens.len() {
        match &tokens[i..] {
            ["let" | "fn", "ui" | "Label", ..] => return Ok(()),
            [id, ":", "=", rest @ ..] => {
                // A shadowed label ID cannot be resolved statically.
                let binding = match rest {
                    ["Label", "{", "text", ":", "\"", "\"", "+", var, ..] => Some(*var),
                    _ => None,
                };
                labels.entry(*id).and_modify(|v| *v = None).or_insert(binding);
            }
            ["ui", ".", id, ".", "set_text", "(", "\"", "\"", "+", var, ")", ..]
                if !tokens[..i].ends_with(&["."]) => setters.push((*id, *var)),
            _ => {}
        }
    }
    for (id, variable) in setters {
        if restored.contains(variable) && labels.get(id) == Some(&Some(variable)) {
            return Err(format!(
                "main.splash: {load}() restores {variable} after {id} was created. \
                 Refresh the label at the end of {load}() with ui.{id}.set_text(\"\" + {variable}) \
                 or call the same refresh helper as your button handlers."
            ));
        }
    }
    Ok(())
}

/// View.render forwards to that view's own on_render. Calling it on a
/// static parent aborts the handler even if a child has an on_render.
/// Use only the simple forms in the Studio reference, on scrubbed source.
fn lint_render_targets(code: &str) -> Result<(), String> {
    let mut errors = Vec::new();
    collect_render_targets(code, &mut errors);
    format_lint_errors(errors)
}

fn collect_render_targets(code: &str, errors: &mut Vec<String>) {
    use std::collections::{HashMap, HashSet};

    if !code.contains("render") {
        return;
    }
    let tokens = splash_tokens(code);
    let mut views = HashMap::new();
    let mut parents = Vec::new();
    let mut handlers = HashSet::new();
    let mut aliases = HashSet::new();
    let mut calls = Vec::new();
    for i in 0..tokens.len() {
        match &tokens[i..] {
            ["let" | "fn", name, ..] => { aliases.insert(*name); }
            [id, ":", "=", kind, rest @ ..] => {
                // Duplicate names or indirect constructors cannot be resolved here.
                let direct = (rest.first() == Some(&"{")).then_some(*kind);
                views.entry(*id).and_modify(|v| *v = None).or_insert(direct);
            }
            ["{", ..] => parents.push(match &tokens[..i] {
                [.., id, ":", "=", _] => Some(*id),
                _ => None,
            }),
            ["}", ..] => { parents.pop(); }
            ["on_render", ":", ..] => {
                if let [.., id, "."] = &tokens[..i] {
                    handlers.insert(*id);
                } else if let Some(Some(id)) = parents.last() {
                    handlers.insert(*id);
                }
            }
            ["ui", ".", id, ".", "render", "(", ")", ..] if !tokens[..i].ends_with(&["."]) => {
                calls.push(*id);
            }
            _ => {}
        }
    }
    for id in calls {
        let Some(&Some(kind)) = views.get(id) else { continue };
        if matches!(kind, "View" | "RoundedView" | "SolidView" | "ScrollYView" | "ScrollXView" | "ScrollXYView")
            && !aliases.contains(kind) && !aliases.contains("ui") && !handlers.contains(id)
        {
            push_lint_error(
                errors,
                format!(
                    "main.splash: ui.{id}.render() would stop the handler because {id} has no on_render. \
                     Move changing children into on_render: || {{ ... }} on {id}, target the child that owns on_render, \
                     or use set_text(...) on a named label."
                ),
            );
        }
    }
}

/// Returns true when `ident` appears as a standalone identifier not preceded
/// by `.` (so `self.ui_apple` is allowed as a uniform field, while bare
/// `ui_apple` or `theme.ui_apple` is caught).
fn has_bare_ident(text: &str, ident: &str) -> bool {
    let bytes = text.as_bytes();
    let is_ident = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut offset = 0;
    while let Some(rel) = text[offset..].find(ident) {
        let start = offset + rel;
        let end = start + ident.len();
        let before_ok = start == 0 || (!is_ident(bytes[start - 1]) && bytes[start - 1] != b'.');
        let after_ok = end == bytes.len() || !is_ident(bytes[end]);
        if before_ok && after_ok {
            return true;
        }
        offset = start + 1;
    }
    false
}

#[derive(Serialize, Deserialize)]
struct Receipt {
    owner: Owner,
    profile_id: String,
    since: u64,
    snapshot: String,
    digest: String,
    manifest: String,
    #[serde(default)]
    creator: bool,
}
/// Commit only host-owned, already-admitted bytes. Existing data remains for
/// an update by the same owner; a different conversation cannot take its id.
pub fn install(bundle: &Arc<Bundle>) -> Result<Value, String> {
    let _guard = INSTALL_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if !bundle.valid() {
        return Err("developer grant expired".into());
    }
    let root = base()?;
    let receipts = private_child(&root, "installed")?;
    let path = receipts.join(format!("{}.json", bundle.id));
    let previous = if path.exists() {
        let old: Receipt =
            serde_json::from_slice(&std::fs::read(&path).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
        if old.owner != bundle.owner {
            return Err("this app id belongs to another Studio conversation".into());
        }
        // The receipt proves the owner: a data folder from before owner
        // records is adopted rather than wiped.
        if !data_owner_file(&root, &bundle.id).exists() {
            private_child(&root, "data")?;
            write_private(
                &data_owner_file(&root, &bundle.id),
                &serde_json::to_vec(&bundle.owner).map_err(|e| e.to_string())?,
            )?;
        }
        Some(old.snapshot)
    } else {
        // A receipt whose grant has ended cannot open again, so it must not
        // hold one of the slots; remove it and its snapshot before counting.
        if reap_dead_receipts(&receipts, &root)? >= 16 {
            return Err("Studio supports at most 16 local developer installs".into());
        }
        // Data another conversation's install of this id left behind goes
        // now, not at the first open.
        claim_data(&root, &bundle.id, &bundle.owner)?;
        None
    };
    let receipt = Receipt {
        owner: bundle.owner.clone(),
        profile_id: bundle.dev_tag.profile_id.clone(),
        since: bundle.dev_tag.since,
        snapshot: bundle
            .root
            .file_name()
            .ok_or("invalid snapshot")?
            .to_string_lossy()
            .into_owned(),
        digest: bundle.digest.clone(),
        manifest: std::fs::read_to_string(bundle.root.join("manifest.json"))
            .map_err(|e| e.to_string())?,
        creator: bundle.dev_tag.profile_id == CREATOR_TAG_PROFILE,
    };
    let temp = receipts.join(format!(".{}.tmp", uuid::Uuid::new_v4()));
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&temp)
        .map_err(|e| e.to_string())?;
    file.write_all(&serde_json::to_vec(&receipt).map_err(|e| e.to_string())?)
        .and_then(|_| file.sync_all())
        .map_err(|e| e.to_string())?;
    if !bundle.valid() {
        let _ = std::fs::remove_file(&temp);
        return Err("developer grant expired".into());
    }
    std::fs::rename(&temp, &path).map_err(|e| e.to_string())?;
    bundle
        .retained
        .store(true, std::sync::atomic::Ordering::Release);
    if let Some(old) = previous.filter(|old| uuid::Uuid::parse_str(old).is_ok()) {
        let old = bundle.root.parent().unwrap().join(old);
        if old != bundle.root {
            let _ = std::fs::remove_dir_all(old);
        }
    }
    let mut result = bundle.summary();
    result["installed"] = json!(true);
    Ok(result)
}
/// Removes the receipts whose developer grant has ended, and their snapshots,
/// and returns how many live receipts remain. The app's data folder stays, for
/// a later install of the same id by the same owner.
fn reap_dead_receipts(receipts: &Path, root: &Path) -> Result<usize, String> {
    let mut live = 0;
    for entry in std::fs::read_dir(receipts).map_err(|e| e.to_string())?.flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|s| s != "json") {
            continue;
        }
        let receipt: Option<Receipt> = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok());
        let alive = receipt.as_ref().is_some_and(|r| {
            r.creator
                || crate::dev_mode::tag_valid(&DevTag {
                    profile_id: r.profile_id.clone(),
                    since: r.since,
                })
        });
        if alive {
            live += 1;
            continue;
        }
        if let Some(r) = receipt {
            if uuid::Uuid::parse_str(&r.snapshot).is_ok() {
                let _ = std::fs::remove_dir_all(root.join("bundles").join(&r.snapshot));
            }
        }
        let _ = std::fs::remove_file(&path);
    }
    Ok(live)
}
/// Launcher calls with None; host tools pass the full calling identity.
pub fn installed(id: &str, owner: Option<&Owner>) -> Result<Arc<Bundle>, String> {
    valid_id(id)?;
    let root = base()?;
    let bytes = std::fs::read(root.join("installed").join(format!("{id}.json")))
        .map_err(|_| "no developer install with this id".to_string())?;
    if bytes.len() > 128 * 1024 {
        return Err("invalid developer receipt".into());
    }
    let receipt: Receipt = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    if owner.is_some_and(|o| o != &receipt.owner) {
        return Err("this app belongs to another Studio conversation".into());
    }
    let tag = DevTag {
        profile_id: receipt.profile_id,
        since: receipt.since,
    };
    if !receipt.creator
        && (!crate::dev_mode::tag_valid(&tag)
            || !crate::dev_mode::grants_all(super::app_of_peer(&receipt.owner.app)))
    {
        return Err("developer grant expired".into());
    }
    uuid::Uuid::parse_str(&receipt.snapshot).map_err(|_| "invalid developer snapshot")?;
    let bundle = admit_snapshot(
        root.join("bundles").join(receipt.snapshot),
        receipt.owner,
        tag,
        Some((&receipt.digest, &receipt.manifest)),
    )?;
    if bundle.id != id {
        return Err("developer receipt identity mismatch".into());
    }
    Ok(Arc::new(bundle))
}
/// The installed developer apps, for the launcher. Admission re-reads and
/// re-hashes every receipt and the launcher asks on the UI thread, so the
/// list is kept until an install or removal, a developer-mode change, or two
/// seconds pass.
pub fn installed_apps() -> Vec<Arc<Bundle>> {
    type Cache = (u64, u64, std::time::Instant, Vec<Arc<Bundle>>);
    static CACHE: std::sync::Mutex<Option<Cache>> = std::sync::Mutex::new(None);
    let installs = generation();
    let dev = crate::dev_mode::generation_relaxed();
    if let Some((cached_installs, cached_dev, filled, apps)) =
        CACHE.lock().unwrap_or_else(|e| e.into_inner()).as_ref()
    {
        if *cached_installs == installs
            && *cached_dev == dev
            && filled.elapsed() < std::time::Duration::from_secs(2)
        {
            return apps.clone();
        }
    }
    let apps = read_installed_apps();
    *CACHE.lock().unwrap_or_else(|e| e.into_inner()) =
        Some((installs, dev, std::time::Instant::now(), apps.clone()));
    apps
}
fn read_installed_apps() -> Vec<Arc<Bundle>> {
    let Ok(root) = base() else { return Vec::new() };
    let Ok(entries) = std::fs::read_dir(root.join("installed")) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|e| e.path().file_stem()?.to_str().map(str::to_owned))
        .filter_map(|id| installed(&id, None).ok())
        .collect()
}
/// The owner an app id's data folder belongs to, kept beside the folder as
/// `data/<id>.owner.json`, outside the app's storage jail.
fn data_owner_file(root: &Path, id: &str) -> PathBuf {
    root.join("data").join(format!("{id}.owner.json"))
}
/// Claims `data/<id>` for `owner`. A folder another conversation's install
/// left behind (or one without an owner record) is wiped first, so a
/// reinstall of the id under a new grant never opens on the old entries.
fn claim_data(root: &Path, id: &str, owner: &Owner) -> Result<PathBuf, String> {
    let data = private_child(root, "data")?;
    let folder = data.join(id);
    let marker = data_owner_file(root, id);
    let previous: Option<Owner> = std::fs::read(&marker)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok());
    if previous.as_ref() != Some(owner) {
        if folder.exists() {
            std::fs::remove_dir_all(&folder).map_err(|e| e.to_string())?;
        }
        write_private(&marker, &serde_json::to_vec(owner).map_err(|e| e.to_string())?)?;
    }
    private_child(&data, id)
}
fn write_private(path: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let temp = path.with_extension(format!("tmp-{}", uuid::Uuid::new_v4()));
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&temp)
        .map_err(|e| e.to_string())?;
    file.write_all(bytes)
        .and_then(|_| file.sync_all())
        .map_err(|e| e.to_string())?;
    std::fs::rename(&temp, path).map_err(|e| e.to_string())
}
pub fn data_dir(bundle: &Bundle) -> Result<PathBuf, String> {
    if !bundle.valid() {
        return Err("developer grant expired".into());
    }
    claim_data(&base()?, &bundle.id, &bundle.owner)
}
/// Removes a developer install's receipt, snapshot, data folder and owner
/// record; only the owning conversation may.
fn uninstall_at(root: &Path, id: &str, owner: &Owner) -> Result<(), String> {
    valid_id(id)?;
    let path = root.join("installed").join(format!("{id}.json"));
    let bytes =
        std::fs::read(&path).map_err(|_| "no developer install with this id".to_string())?;
    let receipt: Receipt = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    if &receipt.owner != owner {
        return Err("this app belongs to another Studio conversation".into());
    }
    std::fs::remove_file(&path).map_err(|e| e.to_string())?;
    if uuid::Uuid::parse_str(&receipt.snapshot).is_ok() {
        let _ = std::fs::remove_dir_all(root.join("bundles").join(&receipt.snapshot));
    }
    let _ = std::fs::remove_dir_all(root.join("data").join(id));
    let _ = std::fs::remove_file(data_owner_file(root, id));
    Ok(())
}
/// `studio.uninstall`: refused while an instance of the app is open.
pub fn uninstall(id: &str, owner: &Owner) -> Result<Value, String> {
    let _guard = INSTALL_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if crate::studio::apps::app_is_open(id) {
        return Err("close the app's open instance first".into());
    }
    uninstall_at(&base()?, id, owner)?;
    Ok(json!({"app_id": id, "uninstalled": true}))
}

static GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub fn generation() -> u64 {
    GENERATION.load(std::sync::atomic::Ordering::Acquire)
}

fn creator_owner() -> Owner {
    Owner {
        app: "studio".to_string(),
        account: None,
        session: "creator-local".to_string(),
        context: None,
    }
}

pub(super) fn creator_tag() -> DevTag {
    DevTag {
        profile_id: CREATOR_TAG_PROFILE.to_string(),
        since: 0,
    }
}

// Use the same descriptor-relative, bounded tree walk for saved projects as
// for their original previews. Nested artwork participates in the digest.
fn project_folder(src_dir: &Path) -> Result<(Workspace, &str), String> {
    let parent = src_dir.parent().ok_or("missing project directory")?;
    let name = src_dir
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("invalid project folder")?;
    Ok((Workspace::open(parent, None)?, name))
}

/// Copy an admitted snapshot into a newly created, private empty directory.
pub(crate) fn copy_creator_files(src_dir: &Path, dst_dir: &Path) -> Result<(), String> {
    let (scope, name) = project_folder(src_dir)?;
    scope.copy_bundle(name, dst_dir, MAX_FILES, MAX_BYTES, MAX_FILE_BYTES)
}

fn stage_project(src_dir: &Path, owner: Owner, tag: DevTag) -> Result<Arc<Bundle>, String> {
    let (scope, name) = project_folder(src_dir)?;
    stage_snapshot(&scope, name, owner, tag)
}

/// Validate a saved creator project without retaining the staged copy or
/// asking the authoring agent to change its source.
pub fn check_creator_dir(src_dir: &Path) -> Result<Value, String> {
    Ok(stage_project(src_dir, creator_owner(), creator_tag())?.summary())
}

/// Stage, admit, and persistently install a creator project built inside
/// OctoSense Studio under Creator Sandbox (ADR 0016 §2).
pub fn install_creator_dir(src_dir: &Path) -> Result<Value, String> {
    let bundle = stage_project(src_dir, creator_owner(), creator_tag())?;
    let mut out = install(&bundle)?;
    out["id"] = json!(bundle.id);
    GENERATION.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
    makepad_widgets::makepad_platform::SignalToUI::set_ui_signal();
    Ok(out)
}

/// A user-initiated review runs verified source with fresh disposable data
/// and has no automation grant or installed-app identity.
pub(crate) fn open_project_preview(src_dir: &Path, app_id: &str) -> Result<String, String> {
    if !super::studio::is_tool("studio.open") {
        return Err("Studio previews require a development build.".into());
    }
    let bundle = stage_project(src_dir, creator_owner(), creator_tag())?;
    if bundle.id != app_id {
        return Err("Preview belongs to a different project.".into());
    }
    open_bundle(bundle, false)
}

fn project_preview_call(call: &HostToolCall) -> bool {
    let valid_session = call.session_id == SYSTEM_SESSION
        || crate::system_chat::session::is_studio_session(&call.session_id);
    call.caller_kind == CallerKind::System
        && call.calling_app == SYSTEM
        && call.peer.is_none()
        && call.account.is_none()
        && call.context_id.is_none()
        && valid_session
        && call.trigger == TurnTrigger::Person
        && !call.turn_id.is_empty()
}

/// The limits a bundle's isolate runs under, for its preview and its VM check.
fn isolate_limits(bundle: &Bundle) -> crate::studio::apps::IsolateLimits {
    crate::studio::apps::IsolateLimits {
        storage_quota: if bundle.policy.allows("storage") {
            bundle.policy.storage_bytes
        } else {
            0
        },
        instruction_budget: bundle.policy.instruction_budget,
        memory_bytes: bundle.policy.memory_bytes,
    }
}

/// Run a bundle's VM check on the UI thread and wait for its verdict: `Err`
/// is a source that failed, `Ok` says whether the check passed or was skipped.
/// A check that cannot run (Home is not in front, the UI thread did not get
/// to it) leaves the bundle unjudged instead of failing it: `studio.open`
/// evaluates the same source under the same limits and reports a failure then.
fn vm_check(bundle: &Bundle, timeout_ms: u64, stopped: impl Fn() -> bool) -> Result<String, String> {
    if !crate::studio::apps::is_ui_ready() {
        return Ok("skipped: ui_not_ready".into());
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let withdraw = match crate::studio::apps::submit_validate(
        bundle.source.clone(),
        isolate_limits(bundle),
        tx,
    ) {
        Ok(withdraw) => withdraw,
        Err(reason) if reason == "not_foreground" || reason == "studio_busy" => {
            return Ok(format!("skipped: {reason}"));
        }
        Err(reason) => return Err(reason),
    };
    let wait = std::time::Duration::from_millis(timeout_ms.saturating_sub(500).clamp(1, 15_000));
    await_vm_check(&rx, &withdraw, wait, stopped)
}

fn await_vm_check(
    verdict: &std::sync::mpsc::Receiver<Result<(), crate::studio::apps::CheckError>>,
    withdraw: &std::sync::atomic::AtomicBool,
    wait: std::time::Duration,
    stopped: impl Fn() -> bool,
) -> Result<String, String> {
    use crate::studio::apps::CheckError;
    use std::sync::mpsc::RecvTimeoutError;
    let deadline = std::time::Instant::now() + wait;
    loop {
        if stopped() {
            withdraw.store(true, std::sync::atomic::Ordering::Release);
            return Err("studio_cancelled_or_timed_out".into());
        }
        if std::time::Instant::now() >= deadline {
            // Withdrawn, so a late UI turn does not run code nobody waits for.
            withdraw.store(true, std::sync::atomic::Ordering::Release);
            return Ok("skipped: studio_timeout".into());
        }
        match verdict.recv_timeout(std::time::Duration::from_millis(25)) {
            Ok(Ok(())) => return Ok("passed".into()),
            Ok(Err(CheckError::Source(detail))) => {
                if detail.contains("expected Draw") && detail.contains("got object") {
                    return Err(format!(
                        "{detail} (Hint: use '+:' instead of ':' to override Splash draw blocks, e.g. draw_bg +: {{color: ...}} and draw_text +: {{color: ...}})"
                    ));
                }
                return Err(detail);
            }
            Ok(Err(CheckError::Unavailable(reason))) => return Ok(format!("skipped: {reason}")),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Ok("skipped: check_dropped".into()),
        }
    }
}

fn owner_key(owner: &Owner) -> String {
    serde_json::to_string(owner).expect("owner serializes")
}
fn open_bundle(bundle: Arc<Bundle>, persistent: bool) -> Result<String, String> {
    if !bundle.valid() {
        return Err("developer grant expired".into());
    }
    let instance_id = uuid::Uuid::new_v4().to_string();
    let jail = if persistent {
        if !bundle.root.join("manifest.json").is_file() {
            return Err("developer install removed".into());
        }
        data_dir(&bundle)?
    } else {
        sweep_stale_previews();
        private_child(&private_child(&base()?, "previews")?, &instance_id)?
    };
    let limits = isolate_limits(&bundle);
    let admission = crate::studio::apps::stage_open(crate::studio::apps::OpenSpec {
        instance_id: instance_id.clone(),
        review: None,
        app_id: if persistent {
            Some(bundle.id.clone())
        } else {
            None
        },
        owner: owner_key(&bundle.owner),
        dev_tag: bundle.dev_tag.clone(),
        source: bundle.source.clone(),
        storage_quota: limits.storage_quota,
        instruction_budget: limits.instruction_budget,
        memory_bytes: limits.memory_bytes,
        jail: jail.clone(),
        persistent,
        title: bundle.name.clone(),
    });
    if let Err(error) = admission {
        if !persistent {
            let _ = std::fs::remove_dir_all(&jail);
        }
        return Err(error);
    }
    Ok(instance_id)
}
/// A person launches a validated installed receipt through the same UI queue.
pub fn request_launch_installed(id: &str) -> Result<String, String> {
    // The launcher's own list, so a launch re-hashes nothing on the UI
    // thread; `open_bundle` checks the grant again.
    let bundle = match installed_apps().into_iter().find(|b| b.id == id) {
        Some(bundle) => bundle,
        None => installed(id, None)?,
    };
    open_bundle(bundle, true)
}
/// Previews from an earlier process belong to nobody: removed once per
/// process, before this one makes its first.
fn sweep_stale_previews() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        if let Ok(root) = base() {
            let _ = std::fs::remove_dir_all(root.join("previews"));
        }
    });
}

pub fn execute(
    call: &HostToolCall,
    root: &Path,
    tag: &DevTag,
    cancel: &std::sync::atomic::AtomicBool,
    reply: &crate::ai_host::app_peers::host_tools::ToolReply,
) -> crate::ai_host::app_peers::host_tools::ToolOutcome {
    use crate::ai_host::app_peers::host_tools::ToolOutcome;
    let run = || -> Result<Value, String> {
        // The Creator tag keeps a disposable preview visible to the person.
        // It grants no automation by itself. Bind every tool to the live
        // Studio turn and give it a distinct owner from manual local apps.
        let preview_id = if tag == &creator_tag() {
            Some(crate::system_chat::preview_target(call).ok_or("Studio preview expired")?)
        } else {
            None
        };
        let authorized = || match &preview_id {
            Some(id) => crate::system_chat::preview_target(call).as_ref() == Some(id),
            None => super::studio::authorized(super::app_of_peer(&call.calling_app), tag),
        };
        let check_id = |bundle: &Bundle| -> Result<(), String> {
            if preview_id.as_ref().is_some_and(|id| id != &bundle.id) {
                return Err("Use the assigned Studio project ID in manifest.json.".into());
            }
            if !authorized() { return Err("studio_grant_expired".into()); }
            Ok(())
        };
        let scope = Workspace::open(root, call.context_id.as_deref())?;
        let owner = if preview_id.is_some() {
            Owner { session: format!("creator-preview-{}", call.turn_id), ..creator_owner() }
        } else {
            Owner::of(call)
        };
        let mut project_preview = None;
        let mut guard = OpenGuard {
            instance: None,
            owner: owner_key(&owner),
            tag: tag.clone(),
        };
        let mut opened_summary = None;
        let mut output = None;
        let (instance_id, action) = match call.name.as_str() {
            "studio.bundle_check" | "studio.install" => {
                let bundle = stage_with_expected_id(
                    &scope,
                    call.args["bundle_path"].as_str().unwrap_or(""),
                    owner,
                    tag.clone(),
                    preview_id.as_deref(),
                )?;
                check_id(&bundle)?;
                if cancel.load(std::sync::atomic::Ordering::Acquire) || !reply.is_open() {
                    return Err("studio_cancelled".into());
                }
                scope.verify(root, call.context_id.as_deref())?;
                if call.name == "studio.install" {
                    let result = install(&bundle)?;
                    GENERATION.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
                    makepad_widgets::SignalToUI::set_ui_signal();
                    return Ok(result);
                }
                let vm_check = vm_check(&bundle, call.timeout_ms, || {
                    cancel.load(std::sync::atomic::Ordering::Acquire)
                        || !reply.is_open()
                        || !authorized()
                })?;
                let main_changed = preview_id.as_ref().and_then(|_| {
                    crate::studio_app::store::main_splash_changed(&call.turn_id, bundle.source.as_bytes())
                });
                let mut summary = bundle.check_summary(main_changed);
                summary["vm_check"] = json!(vm_check);
                if preview_id.is_some()
                    && crate::studio::apps::preview_needs_reload(
                        &guard.owner,
                        tag,
                        &bundle.source,
                    )
                {
                    summary["preview_reload_needed"] = json!(true);
                    summary["hint"] = json!(
                        "main.splash changed since your open preview. Call studio.open again to reload the live preview before calling studio.inspect."
                    );
                }
                return Ok(summary);
            }
            "studio.uninstall" => {
                let result = uninstall(call.args["app_id"].as_str().unwrap_or(""), &owner)?;
                GENERATION.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
                makepad_widgets::SignalToUI::set_ui_signal();
                return Ok(result);
            }
            "studio.open" => {
                let path = call.args["bundle_path"].as_str();
                let id = call.args["app_id"].as_str();
                if path.is_some() == id.is_some() {
                    return Err("supply exactly one of bundle_path or app_id".into());
                }
                let persistent = id.is_some();
                let bundle = if let Some(id) = id {
                    installed(id, Some(&owner))?
                } else {
                    stage_with_expected_id(
                        &scope,
                        path.unwrap(),
                        owner.clone(),
                        tag.clone(),
                        preview_id.as_deref(),
                    )?
                };
                check_id(&bundle)?;
                // Keep the admitted bytes alive through layout. The Assistant
                // can edit the workspace again before Ready arrives.
                if let Some(path) = path.filter(|_| project_preview_call(call)) {
                    project_preview = Some((path, Arc::clone(&bundle)));
                }
                if !persistent && preview_id.is_some() {
                    let closing = crate::studio::apps::close_disposable_previews_for_reopen(
                        &guard.owner,
                        tag,
                    );
                    if !closing.is_empty() {
                        let _ = crate::studio::apps::wait_closed(
                            &closing,
                            std::time::Duration::from_secs(3),
                            || {
                                cancel.load(std::sync::atomic::Ordering::Acquire)
                                    || !reply.is_open()
                                    || !authorized()
                            },
                        );
                    }
                }
                opened_summary = Some(bundle.summary());
                let instance = open_bundle(bundle, persistent)?;
                guard.instance = Some(instance.clone());
                (instance, crate::studio::apps::Action::Ready)
            }
            "studio.input" => {
                let kind = call.args["action"].as_str().unwrap_or("");
                let text = call.args["text"].as_str().map(str::to_owned);
                let delta_y = call.args["delta_y"].as_f64();
                if kind == "scroll" && (delta_y.is_none() || text.is_some()) {
                    return Err("scroll requires delta_y and no text".into());
                }
                if kind != "scroll" && delta_y.is_some() {
                    return Err("delta_y is only for scroll".into());
                }
                if kind == "text" && text.is_none() {
                    return Err("text action requires text".into());
                }
                if kind == "tap" && text.is_some() {
                    return Err("tap action takes no text".into());
                }
                (
                    call.args["instance_id"].as_str().unwrap_or("").into(),
                    crate::studio::apps::Action::Input {
                        widget_id: call.args["widget_id"].as_str().unwrap_or("").into(),
                        kind: kind.into(),
                        text,
                        delta_y,
                    },
                )
            }
            "studio.inspect" => {
                let file = scope.output()?;
                let action = crate::studio::apps::Action::Inspect {
                    output: file.file.try_clone().map_err(|e| e.to_string())?,
                };
                output = Some(file);
                (
                    call.args["instance_id"].as_str().unwrap_or("").into(),
                    action,
                )
            }
            "studio.close" => (
                call.args["instance_id"].as_str().unwrap_or("").into(),
                crate::studio::apps::Action::Close,
            ),
            _ => return Err("unsupported Studio operation".into()),
        };
        let (tx, rx) = std::sync::mpsc::channel();
        crate::studio::apps::submit(crate::studio::apps::Request {
            id: call.call_id.clone(),
            preview_live: if preview_id.is_some() {
                Some(crate::system_chat::preview_lifetime(&call.turn_id).ok_or("Studio preview expired")?)
            } else {
                None
            },
            owner: owner_key(&owner),
            dev_tag: tag.clone(),
            instance_id: instance_id.clone(),
            action,
            reply: tx,
        })?;
        let deadline = std::time::Instant::now()
            + std::time::Duration::from_millis(
                call.timeout_ms.saturating_sub(500).clamp(1, 25_000),
            );
        let mut result = loop {
            if cancel.load(std::sync::atomic::Ordering::Acquire)
                || !reply.is_open()
                || !authorized()
                || std::time::Instant::now() >= deadline
            {
                crate::studio::apps::cancel(&call.call_id);
                return Err("studio_cancelled_or_timed_out".into());
            }
            match rx.recv_timeout(std::time::Duration::from_millis(25)) {
                Ok(result) => break result?,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(_) => return Err("studio app runner stopped".into()),
            }
        };
        let verify = || -> Result<(), String> {
            scope.verify(root, call.context_id.as_deref())?;
            if !authorized()
                || !reply.is_open()
                || cancel.load(std::sync::atomic::Ordering::Acquire)
            {
                return Err("studio_cancelled".into());
            }
            Ok(())
        };
        verify()?;
        if let Some((path, bundle)) = project_preview {
            if result["ready"] != true || result["instance_id"] != instance_id {
                return Err("Studio preview did not finish opening.".into());
            }
            crate::studio_app::store::capture_generated(
                &call.turn_id,
                path,
                &bundle.id,
                &bundle.root,
                &instance_id,
                verify,
            )?;
        }
        if call.name == "studio.input" && preview_id.is_some() {
            crate::studio_app::store::record_input_tested(&call.turn_id, &instance_id);
        }
        if let Some(summary) = opened_summary {
            result["instance_id"] = json!(instance_id);
            result["bundle"] = summary;
        }
        if let Some(output) = output {
            use std::io::Write;
            result["path"] = json!(output.path());
            // Line-oriented diagnostics let read_file offset/limit recover a
            // bounded section through the kernel's own model-output budget.
            let bytes = serde_json::to_vec_pretty(&result).map_err(|e| e.to_string())?;
            if bytes.len() > INSPECT_ARTIFACT_BYTES {
                return Err("studio_snapshot_too_large".into());
            }
            let mut artifact = scope.output_json()?;
            artifact
                .file
                .write_all(&bytes)
                .and_then(|_| artifact.file.sync_all())
                .map_err(|e| e.to_string())?;
            let offset = call
                .args
                .get("offset")
                .map(|v| {
                    v.as_u64()
                        .and_then(|n| usize::try_from(n).ok())
                        .ok_or("studio_inspect_offset_invalid")
                })
                .transpose()?
                .unwrap_or(0);
            let input_untested = preview_id.is_some()
                && crate::studio_app::store::is_input_tested(&call.turn_id, &instance_id) == Some(false);
            result = compact_inspect_with_input(&result, artifact.path(), offset, input_untested)?;
            // Both guards unlink on any error, including revocation or a
            // replaced context directory during artifact serialization.
            verify()?;
            output.keep();
            artifact.keep();
            if preview_id.is_some() {
                let status = result["snapshot"]["checks"]["label_contrast"]["status"].as_str().unwrap_or("unknown");
                crate::studio_app::store::record_contrast(&call.turn_id, &instance_id, status);
            }
        }
        guard.instance = None;
        Ok(result)
    };
    match run() {
        Ok(value) => ToolOutcome::Ok(value),
        Err(why) => ToolOutcome::error("studio_app_failed", why),
    }
}

// The pinned kernel context manager exposes only a 4096-byte prefix of tool
// output to the model. Keep actionable selectors intact inside that budget;
// verbose geometry/tree data lives in the separate caller-scoped artifact.
const INSPECT_REPLY_BYTES: usize = 3800;
const INSPECT_ARTIFACT_BYTES: usize = 1024 * 1024;

// Geometry IDs repeat in lists. Match the finding by node index, then
// include only a bounded sample of text already visible to this caller.
fn visible_text_for_node(snapshot: &Value, visible: &[&Value], index: u64) -> Option<String> {
    let node = snapshot["geometry"]["widgets"]
        .as_array()?
        .iter()
        .find(|n| n["i"].as_u64() == Some(index))?;
    let kind = node["kind"].as_str()?;
    let text = node["text"].as_str()?;
    visible.iter().find(|w| {
        w["type"] == kind
            && w["id"] == node["id"]
            && w["text"].as_str().map(str::trim) == Some(text)
    })?;
    Some(text.chars().take(40).collect())
}

fn first_low_label(snapshot: &Value, visible: &[&Value]) -> Option<Value> {
    let finding = snapshot["checks"]["findings"]
        .as_array()?
        .iter()
        .find(|f| f["code"] == "low_text_contrast")?;
    let index = finding["i"].as_u64()?;
    let ratio = finding["ratio"].as_f64()?;
    let text = visible_text_for_node(snapshot, visible, index)?;
    Some(json!({"ratio":ratio,"text":text}))
}

fn compact_findings(snapshot: &Value, visible: &[&Value], limit: usize) -> Vec<Value> {
    let Some(raw) = snapshot["checks"]["findings"].as_array() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for f in ranked_findings(raw).into_iter().take(limit) {
        let mut entry = serde_json::Map::new();
        for key in ["code", "severity", "id", "other_id", "kind"] {
            if let Some(s) = f[key].as_str() {
                entry.insert(key.into(), json!(s.chars().take(48).collect::<String>()));
            }
        }
        for key in ["x", "y", "w", "h", "cw", "ch", "overlap_w", "overlap_h", "ratio"] {
            if f[key].is_number() {
                entry.insert(key.into(), f[key].clone());
            }
        }
        // Most widgets have no name; their text is what tells them apart.
        for (index, key) in [("i", "text"), ("other_i", "other_text")] {
            let text = match f[index].as_u64() {
                Some(index) => visible_text_for_node(snapshot, visible, index),
                // A widget drawn with no size is in no row; the check kept
                // its text.
                None => f[key].as_str().map(|s| s.chars().take(40).collect()),
            };
            if let Some(text) = text {
                entry.insert(key.into(), json!(text));
            }
        }
        if !entry.is_empty() {
            out.push(Value::Object(entry));
        }
    }
    out
}

/// The order findings are offered in when only a few fit: errors before
/// warnings, and one of every kind before a second of any, so a form full of
/// small fields cannot crowd out the one contrast or overlap warning.
fn ranked_findings(raw: &[Value]) -> Vec<&Value> {
    fn kind_rank(finding: &Value) -> u8 {
        match finding["code"].as_str() {
            Some("low_text_contrast") => 0,
            Some("sibling_overlap") => 1,
            Some("small_tap_target") => 3,
            _ => 2,
        }
    }
    let mut seen: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    let mut ranked: Vec<((u8, usize, u8), &Value)> = raw
        .iter()
        .map(|finding| {
            let nth = seen.entry(finding["code"].as_str().unwrap_or("")).or_default();
            let key = (
                u8::from(finding["severity"] != "error"),
                *nth,
                kind_rank(finding),
            );
            *nth += 1;
            (key, finding)
        })
        .collect();
    // Stable: findings that tie keep the order the checks found them in.
    ranked.sort_by_key(|(key, _)| *key);
    ranked.into_iter().map(|(_, finding)| finding).collect()
}

#[cfg(test)]
fn compact_inspect(full: &Value, snapshot_path: &str, offset: usize) -> Result<Value, String> {
    compact_inspect_with_input(full, snapshot_path, offset, false)
}

fn compact_inspect_with_input(
    full: &Value,
    snapshot_path: &str,
    offset: usize,
    input_untested: bool,
) -> Result<Value, String> {
    let widgets: Vec<&Value> = full["snapshot"]["widgets"]
        .as_array()
        .ok_or("studio_snapshot_widgets_missing")?
        .iter()
        .filter(|w| w["visible"] == true && w["type"] != "Splash")
        .collect();
    if offset > widgets.len() {
        return Err("studio_inspect_offset_out_of_range".into());
    }
    let findings = full["snapshot"]["checks"]["findings"].as_array();
    let contrast = &full["snapshot"]["checks"]["label_contrast"];
    let status = match contrast["status"].as_str() {
        Some("low_contrast") => "low_contrast",
        Some("no_low_contrast_found") => "no_low_contrast_found",
        _ => "unknown",
    };
    let mut summary = json!({
        "status":status, "checked":contrast["checked"].as_u64().unwrap_or(0),
        "low":contrast["low"].as_u64().unwrap_or(0), "unknown":contrast["unknown"].as_u64().unwrap_or(0)
    });
    if let Some(unmeasured) = contrast["controls_unmeasured"].as_u64().filter(|&n| n > 0) {
        summary["controls_unmeasured"] = json!(unmeasured);
    }
    if status == "low_contrast" {
        if let Some(sample) = first_low_label(&full["snapshot"], &widgets) {
            summary["first_low"] = sample;
        }
    }
    let mut top_findings = compact_findings(&full["snapshot"], &widgets, 6);
    let mut runtime_errors: Vec<Value> = full["snapshot"]["checks"]["runtime_errors"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .rev()
                .take(4)
                .rev()
                .filter_map(Value::as_str)
                .map(|s| json!(s.chars().take(160).collect::<String>()))
                .collect()
        })
        .unwrap_or_default();
    let mut checks_out = json!({
        "pass": full["snapshot"]["checks"]["pass"],
        "label_contrast": summary,
        "finding_count": findings.map_or(0, |f| f.len()),
        "error_count": findings.map_or(0, |f| f.iter().filter(|v| v["severity"] == "error").count())
    });
    if !top_findings.is_empty() {
        checks_out["findings"] = Value::Array(top_findings.clone());
    }
    if !runtime_errors.is_empty() {
        checks_out["runtime_errors"] = Value::Array(runtime_errors.clone());
    }
    if input_untested {
        checks_out["input_tested"] = json!(false);
        checks_out["input_hint"] = json!(
            "Run studio.input on at least one interactive control, then studio.inspect to verify its visible effect."
        );
    }
    let mut result = json!({
        "instance_id": full["instance_id"], "path": full["path"],
        "snapshot_path": snapshot_path, "width": full["width"], "height": full["height"],
        "settled": full["settled"], "offset": offset, "total_widgets": widgets.len(),
        "next_offset": null,
        "snapshot": {"widgets": [], "checks": checks_out}
    });
    // Reserve budget for widget selectors by trimming findings if metadata is heavy.
    while !top_findings.is_empty()
        && serde_json::to_vec(&result)
            .map_err(|e| e.to_string())?
            .len()
            > INSPECT_REPLY_BYTES.saturating_sub(600)
    {
        top_findings.pop();
        if top_findings.is_empty() {
            result["snapshot"]["checks"]
                .as_object_mut()
                .unwrap()
                .remove("findings");
        } else {
            result["snapshot"]["checks"]["findings"] = Value::Array(top_findings.clone());
        }
    }
    for (i, widget) in widgets.iter().enumerate().skip(offset) {
        let mut row = json!({"selector":widget["selector"], "type":widget["type"],
            "visible":true, "enabled":widget["enabled"]});
        for field in ["text", "value"] {
            if let Some(text) = widget[field].as_str() {
                let mut end = text.len().min(160);
                while !text.is_char_boundary(end) {
                    end -= 1;
                }
                row[field] = json!(&text[..end]);
                if end < text.len() {
                    row[format!("{field}_truncated")] = json!(true);
                }
            }
        }
        for field in ["checked", "selected"] {
            if !widget[field].is_null() {
                row[field] = widget[field].clone();
            }
        }
        result["snapshot"]["widgets"]
            .as_array_mut()
            .unwrap()
            .push(row);
        result["next_offset"] = if i + 1 < widgets.len() {
            json!(i + 1)
        } else {
            Value::Null
        };
        let mut fits = serde_json::to_vec(&result).map_err(|e| e.to_string())?.len()
            <= INSPECT_REPLY_BYTES;
        // A page must return at least one row or the caller cannot move on.
        // The inline findings and errors are also in the snapshot file, so
        // they give way first: findings from the least urgent, then the
        // oldest errors.
        while !fits && i == offset {
            let checks = result["snapshot"]["checks"].as_object_mut().unwrap();
            if top_findings.pop().is_some() {
                if top_findings.is_empty() {
                    checks.remove("findings");
                } else {
                    checks.insert("findings".into(), Value::Array(top_findings.clone()));
                }
            } else if !runtime_errors.is_empty() {
                runtime_errors.remove(0);
                if runtime_errors.is_empty() {
                    checks.remove("runtime_errors");
                } else {
                    checks.insert("runtime_errors".into(), Value::Array(runtime_errors.clone()));
                }
            } else {
                return Err("studio_widget_selector_exceeds_reply_budget".into());
            }
            fits = serde_json::to_vec(&result).map_err(|e| e.to_string())?.len()
                <= INSPECT_REPLY_BYTES;
        }
        if !fits {
            result["snapshot"]["widgets"].as_array_mut().unwrap().pop();
            result["next_offset"] = json!(i);
            break;
        }
    }
    if serde_json::to_vec(&result)
        .map_err(|e| e.to_string())?
        .len()
        > INSPECT_REPLY_BYTES
    {
        return Err("studio_inspect_metadata_exceeds_reply_budget".into());
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_vm_check_the_ui_never_runs_leaves_the_bundle_unjudged() {
        use crate::studio::apps::CheckError;
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::time::Duration;
        let never = || false;

        // The UI thread did not turn: skipped, not failed, and the queued
        // entry is withdrawn so a later turn does not run it.
        let (_held, verdict) = std::sync::mpsc::channel();
        let withdraw = AtomicBool::new(false);
        assert_eq!(
            await_vm_check(&verdict, &withdraw, Duration::from_millis(30), never),
            Ok("skipped: studio_timeout".into())
        );
        assert!(withdraw.load(Ordering::Acquire));

        // Home left the foreground while the check waited.
        let (answer, verdict) = std::sync::mpsc::channel();
        answer.send(Err(CheckError::Unavailable("not_foreground".into()))).unwrap();
        let withdraw = AtomicBool::new(false);
        assert_eq!(
            await_vm_check(&verdict, &withdraw, Duration::from_secs(5), never),
            Ok("skipped: not_foreground".into())
        );

        // A verdict is passed on as it is.
        let (answer, verdict) = std::sync::mpsc::channel();
        answer.send(Ok(())).unwrap();
        assert_eq!(
            await_vm_check(&verdict, &withdraw, Duration::from_secs(5), never),
            Ok("passed".into())
        );
        let (answer, verdict) = std::sync::mpsc::channel();
        answer.send(Err(CheckError::Source("main.splash VM check failed: main.splash:2:1: x".into()))).unwrap();
        assert_eq!(
            await_vm_check(&verdict, &withdraw, Duration::from_secs(5), never),
            Err("main.splash VM check failed: main.splash:2:1: x".into())
        );

        // A cancelled call still ends as one, and withdraws its check.
        let (_held, verdict) = std::sync::mpsc::channel();
        let withdraw = AtomicBool::new(false);
        assert_eq!(
            await_vm_check(&verdict, &withdraw, Duration::from_secs(5), || true),
            Err("studio_cancelled_or_timed_out".into())
        );
        assert!(withdraw.load(Ordering::Acquire));
    }

    #[test]
    fn check_scratch_is_private_and_separate_for_each_check() {
        use std::os::unix::fs::PermissionsExt;
        let first = check_scratch().unwrap();
        let second = check_scratch().unwrap();
        assert_ne!(first, second);
        for dir in [&first, &second] {
            assert!(dir.starts_with(base().unwrap().join("checks")));
            let mode = std::fs::metadata(dir).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o700);
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn inspect_pages_keep_the_populated_label_warning_separate_from_layout() {
        let title = "路径😀".repeat(120);
        let mut widgets: Vec<Value> = (0..60).map(|i| json!({
            "selector":format!("more@{i}"),"type":"Button","visible":true,"enabled":true
        })).collect();
        widgets.push(json!({"id":"-","selector":"-@8","type":"Label","visible":true,"text":title}));
        let mut full = json!({"snapshot":{
            "widgets":widgets,
            "geometry":{"widgets":[
                {"i":7,"id":"-","kind":"Label","text":"wrong row"},
                {"i":18,"id":"-","kind":"Label","text":title}
            ]},
            "checks":{"pass":true,
                "findings":[{"code":"low_text_contrast","severity":"warning","i":18,"id":"-","ratio":1.02}],
                "label_contrast":{"status":"low_contrast","checked":5,"low":1,"unknown":2,"detail":"x".repeat(5000)}
            }
        }});
        for offset in [0, 60] {
            let page = compact_inspect(&full, "artifact.json", offset).unwrap();
            let checks = &page["snapshot"]["checks"];
            assert_eq!(checks["pass"], true);
            assert_eq!(checks["error_count"], 0);
            assert_eq!(checks["label_contrast"], json!({
                "status":"low_contrast","checked":5,"low":1,"unknown":2,
                "first_low":{"ratio":1.02,"text":title.chars().take(40).collect::<String>()}
            }));
            assert!(serde_json::to_vec(&page).unwrap().len() <= INSPECT_REPLY_BYTES);
        }
        full["snapshot"]["widgets"][60]["visible"] = json!(false);
        let page = compact_inspect(&full, "artifact.json", 0).unwrap();
        assert!(page["snapshot"]["checks"]["label_contrast"].get("first_low").is_none());
    }

    #[test]
    fn inspect_does_not_infer_contrast_from_passing_layout() {
        let mut full = json!({"snapshot":{"widgets":[],"checks":{"pass":true,"findings":[]}}});
        for status in [None, Some("unknown"), Some("no_low_contrast_found")] {
            if let Some(status) = status {
                full["snapshot"]["checks"]["label_contrast"] = json!({
                    "status":status,"checked":3,"low":0,"unknown":u64::from(status == "unknown")
                });
            }
            let page = compact_inspect(&full, "artifact.json", 0).unwrap();
            let contrast = &page["snapshot"]["checks"]["label_contrast"];
            assert_eq!(contrast["status"], status.unwrap_or("unknown"));
            assert!(contrast.get("first_low").is_none());
        }
    }

    #[test]
    fn inspect_pages_fit_model_budget_without_losing_unicode_selectors() {
        let widgets: Vec<Value> = (0..100).map(|i| json!({
            "selector":format!("完成任务{i}@0"),"type":"Button", "visible":true,"enabled":true,
            "text":"中文😀\"\n".repeat(1000), "value":"记录".repeat(100), "checked":false
        })).collect();
        let full = json!({"instance_id":"test", "path":".studio-test.png", "width":1080,
            "height":2000,"settled":false,"snapshot":{"widgets":widgets,
            "checks":{"pass":true,"findings":[]},"geometry":{"large":"x".repeat(50000)},"tree":"verbose"}});
        let mut offset = 0;
        let mut seen = Vec::new();
        loop {
            let page = compact_inspect(&full, ".studio-test.json", offset).unwrap();
            let serialized = serde_json::to_vec(&page).unwrap();
            assert!(serialized.len() <= INSPECT_REPLY_BYTES);
            let rows = page["snapshot"]["widgets"].as_array().unwrap();
            assert!(!rows.is_empty());
            for row in rows {
                assert_eq!(row["text_truncated"], true);
                assert_eq!(row["value_truncated"], true);
                seen.push(row["selector"].as_str().unwrap().to_owned());
            }
            match page["next_offset"].as_u64() {
                Some(next) => {
                    assert!(next as usize > offset);
                    offset = next as usize;
                }
                None => break,
            }
        }
        assert_eq!(
            seen,
            (0..100)
                .map(|i| format!("完成任务{i}@0"))
                .collect::<Vec<_>>()
        );
        assert!(compact_inspect(&full, "artifact.json", 101).is_err());
    }
    #[test]
    fn inspect_paging_excludes_hidden_and_source_widgets_and_refuses_unpageable_selector() {
        let mut full = json!({"snapshot":{"widgets":[
            {"type":"Splash","visible":true,"selector":"source@0"},
            {"type":"Button","visible":false,"selector":"hidden@0"},
            {"type":"Button","visible":true,"enabled":false,"selector":"disabled@0","text":"No"}
        ],"checks":{"pass":false,"findings":[{"severity":"error"},{"severity":"warning"}]}}});
        let page = compact_inspect(&full, "artifact.json", 0).unwrap();
        assert_eq!(page["total_widgets"], 1);
        assert_eq!(page["snapshot"]["widgets"][0]["selector"], "disabled@0");
        assert_eq!(page["snapshot"]["checks"]["error_count"], 1);
        assert!(
            compact_inspect(&full, "artifact.json", 1).unwrap()["snapshot"]["widgets"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        full["snapshot"]["widgets"][2]["selector"] = json!("x".repeat(4000));
        assert!(compact_inspect(&full, "artifact.json", 0).is_err());
    }

    #[test]
    fn compact_inspect_surfaces_prioritized_findings_and_runtime_errors_within_budget() {
        let full = json!({"snapshot":{
            "widgets":[
                {"id":"save","selector":"save@0","type":"Button","visible":true,"enabled":true,"text":"Save Expense"},
                {"id":"hidden","selector":"hidden@0","type":"Label","visible":false,"text":"Secret"}
            ],
            "geometry":{"widgets":[
                {"i":2,"id":"save","kind":"Button","text":"Save Expense"},
                {"i":3,"id":"hidden","kind":"Label","text":"Secret"}
            ]},
            "checks":{
                "pass":false,
                "findings":[
                    {"code":"small_tap_target","severity":"warning","id":"chip","kind":"Button","w":30,"h":30},
                    {"code":"text_clipped","severity":"error","i":2,"id":"save","kind":"Button","w":120,"h":48,"cw":60,"ch":48},
                    {"code":"low_text_contrast","severity":"warning","i":3,"id":"hidden","ratio":1.2}
                ],
                "runtime_errors":["main.splash:12:4: variable missing not found"],
                "label_contrast":{"status":"low_contrast","checked":1,"low":1,"unknown":0}
            }
        }});
        let page = compact_inspect(&full, "artifact.json", 0).unwrap();
        let checks = &page["snapshot"]["checks"];
        assert_eq!(checks["error_count"], 1);
        assert_eq!(checks["finding_count"], 3);
        let findings = checks["findings"].as_array().unwrap();
        assert_eq!(findings[0]["code"], "text_clipped");
        assert_eq!(findings[0]["id"], "save");
        assert_eq!(findings[0]["text"], "Save Expense");
        assert_eq!(findings[0]["cw"], 60);
        // Hidden widget text must not leak into compact findings either.
        let hidden = findings.iter().find(|f| f["id"] == "hidden").unwrap();
        assert!(hidden.get("text").is_none());
        assert_eq!(
            checks["runtime_errors"],
            json!(["main.splash:12:4: variable missing not found"])
        );
        assert!(serde_json::to_vec(&page).unwrap().len() <= INSPECT_REPLY_BYTES);
    }

    #[test]
    fn inline_findings_show_one_of_each_kind_before_more_of_any() {
        // A form of small fields, then the two warnings that matter more.
        let mut findings: Vec<Value> = (0..8)
            .map(|n| json!({"code":"small_tap_target","severity":"warning","id":"-","kind":"TextInput","x":16,"y":40 + n * 40,"w":240,"h":36}))
            .collect();
        findings.push(json!({"code":"sibling_overlap","severity":"warning","i":4,"other_i":5,"id":"-","other_id":"-","overlap_w":80,"overlap_h":18}));
        findings.push(json!({"code":"low_text_contrast","severity":"warning","i":4,"id":"-","kind":"Label","ratio":1.4}));
        findings.push(json!({"code":"zero_size_widget","severity":"error","id":"-","kind":"Button","text":"Save","w":0,"h":48}));
        let full = json!({"snapshot":{
            "widgets":[
                {"id":"-","selector":"-@0","type":"Label","visible":true,"enabled":true,"text":"Total"},
                {"id":"-","selector":"-@1","type":"Label","visible":true,"enabled":true,"text":"Balance"}
            ],
            "geometry":{"widgets":[
                {"i":4,"id":"-","kind":"Label","text":"Total"},
                {"i":5,"id":"-","kind":"Label","text":"Balance"}
            ]},
            "checks":{"pass":false,"findings":findings,
                "label_contrast":{"status":"low_contrast","checked":2,"low":1,"unknown":0,"controls_unmeasured":3}}
        }});
        let page = compact_inspect(&full, "artifact.json", 0).unwrap();
        let checks = &page["snapshot"]["checks"];
        let inline = checks["findings"].as_array().unwrap();
        let codes: Vec<&str> = inline.iter().filter_map(|f| f["code"].as_str()).collect();
        assert_eq!(
            codes,
            ["zero_size_widget", "low_text_contrast", "sibling_overlap", "small_tap_target", "small_tap_target", "small_tap_target"]
        );
        assert_eq!(checks["finding_count"], 11);
        // Unnamed widgets are told apart by their text and position.
        assert_eq!(inline[0]["text"], "Save");
        assert_eq!((&inline[2]["text"], &inline[2]["other_text"]), (&json!("Total"), &json!("Balance")));
        assert_eq!((&inline[3]["x"], &inline[3]["y"]), (&json!(16), &json!(40)));
        // Controls nobody could measure are not folded into a clean count.
        assert_eq!(checks["label_contrast"]["controls_unmeasured"], 3);
        assert!(serde_json::to_vec(&page).unwrap().len() <= INSPECT_REPLY_BYTES);
    }

    #[test]
    fn inline_findings_and_errors_give_way_to_the_first_widget_row() {
        // Quotes double when serialized: this row is over 700 bytes, more
        // than the 600 the findings leave free.
        let long = "\"".repeat(160);
        let findings: Vec<Value> = (0..6)
            .map(|n| json!({"code":"text_clipped","severity":"error","id":format!("field_with_a_long_descriptive_name_{n:02}_padding_pad"),
                "kind":"TextInput","x":16,"y":n * 60,"w":240,"h":48,"cw":120,"ch":48}))
            .collect();
        let errors: Vec<Value> = (0..4).map(|n| json!(format!("main.splash:{n}:1: {}", "e".repeat(150)))).collect();
        let app = |path_len: usize, widgets: Value| {
            json!({
                "instance_id":"i".repeat(100), "path":"p".repeat(path_len), "width":390, "height":844, "settled":true,
                "snapshot":{
                    "widgets":widgets,
                    "geometry":{"widgets":[]},
                    "checks":{"pass":false,"findings":findings,"runtime_errors":errors,
                        "label_contrast":{"status":"unknown","checked":0,"low":0,"unknown":0}}
                }
            })
        };
        // The longest screenshot path that still leaves all six findings in
        // the reply before any row is added.
        let path_len = (0..2000)
            .rev()
            .find(|&len| {
                compact_inspect(&app(len, json!([])), "artifact.json", 0).unwrap()["snapshot"]["checks"]
                    ["findings"]
                    .as_array()
                    .map_or(0, Vec::len)
                    == 6
            })
            .unwrap();
        let full = app(
            path_len,
            json!([
                {"id":"note","selector":"note@0","type":"TextInput","visible":true,"enabled":true,"text":long,"value":long},
                {"id":"next","selector":"next@0","type":"Button","visible":true,"enabled":true,"text":"Next"}
            ]),
        );
        let page = compact_inspect(&full, "artifact.json", 0)
            .expect("a page that fits without its inline findings must still be returned");
        let rows = page["snapshot"]["widgets"].as_array().unwrap();
        assert_eq!(rows[0]["selector"], "note@0");
        let checks = &page["snapshot"]["checks"];
        // The counts still say what the snapshot file holds.
        assert_eq!((&checks["finding_count"], &checks["error_count"]), (&json!(6), &json!(6)));
        let inline = checks["findings"].as_array().map_or(0, Vec::len);
        assert!(inline < 6, "some findings had to go: {checks}");
        // Errors outlast findings: none is dropped while a finding remains.
        if inline > 0 {
            assert_eq!(checks["runtime_errors"].as_array().map_or(0, Vec::len), 4);
        }
        assert!(serde_json::to_vec(&page).unwrap().len() <= INSPECT_REPLY_BYTES);

        // With nothing left to drop the old error still applies.
        let mut bare = full.clone();
        bare["snapshot"]["checks"]["findings"] = json!([]);
        bare["snapshot"]["checks"]["runtime_errors"] = json!([]);
        bare["snapshot"]["widgets"][0]["selector"] = json!("n".repeat(4000));
        assert_eq!(
            compact_inspect(&bare, "artifact.json", 0).unwrap_err(),
            "studio_widget_selector_exceeds_reply_budget"
        );
    }

    #[test]
    fn compact_inspect_preserves_input_untested_hint_on_dense_screens() {
        let widgets: Vec<Value> = (0..45)
            .map(|n| json!({
                "id": format!("row_{n}"),
                "selector": format!("row_{n}@0"),
                "type": "Label",
                "visible": true,
                "enabled": true,
                "text": format!("Reading Log Entry Number {n} — Author Name")
            }))
            .collect();
        let full = json!({
            "instance_id": "inst-dense",
            "path": ".studio-dense.png",
            "width": 1080,
            "height": 2094,
            "settled": true,
            "snapshot": {
                "widgets": widgets,
                "checks": {
                    "pass": true,
                    "label_contrast": {"status": "no_low_contrast_found", "checked": 10, "low": 0, "unknown": 0},
                    "findings": []
                }
            }
        });
        let page = compact_inspect_with_input(&full, "artifact.json", 0, true).unwrap();
        let checks = &page["snapshot"]["checks"];
        assert_eq!(checks["input_tested"], json!(false));
        assert!(checks["input_hint"].as_str().is_some_and(|s| s.contains("studio.input")));
        assert!(serde_json::to_vec(&page).unwrap().len() <= INSPECT_REPLY_BYTES);
    }

    fn owner() -> Owner {
        Owner {
            app: "system".into(),
            account: None,
            session: "system-session".into(),
            context: None,
        }
    }
    fn tag() -> DevTag {
        DevTag {
            profile_id: "test-profile".into(),
            since: 1,
        }
    }
    fn fixture(root: &Path, edit: impl FnOnce(&mut Value)) {
        std::fs::create_dir_all(root).unwrap();
        std::fs::write(root.join("main.splash"), "View{Label{text: \"authored\"}}").unwrap();
        let mut manifest = json!({"schema":1,"id":"dev.studio.planner","version":"0.1.0","name":"Planner","capabilities":["storage"],"integrity":{"bundle_blake3":"pending"}});
        edit(&mut manifest);
        std::fs::write(root.join("manifest.json"), manifest.to_string()).unwrap();
    }
    #[test]
    fn only_a_locally_driven_assistant_turn_can_capture_a_project_preview() {
        let mut call = HostToolCall::parse(&json!({
            "call_id":"open", "name":"studio.open", "turn_id":"build",
            "session_id":SYSTEM_SESSION,
            "args":{"bundle_path":"studio-project"}
        }))
        .unwrap();
        assert!(!project_preview_call(&call));
        call.calling_app = SYSTEM.into();
        assert!(!project_preview_call(&call));
        call.trigger = TurnTrigger::Person;
        assert!(project_preview_call(&call));
        call.peer = Some("other".into());
        assert!(!project_preview_call(&call));
        call.peer = None;
        call.account = Some("other".into());
        assert!(!project_preview_call(&call));
        call.account = None;
        call.context_id = Some("other".into());
        assert!(!project_preview_call(&call));
        call.context_id = None;
        call.session_id = "other".into();
        assert!(!project_preview_call(&call));
    }

    #[test]
    fn preview_check_distinguishes_an_unchanged_seed_from_a_failed_check() {
        let home = crate::app_storage::tests::Scratch::new("studio-check");
        let src = home.0.join("src");
        fixture(&src, |_| {});
        let bundle = admit_snapshot(src, owner(), tag(), None).unwrap();
        assert_eq!(bundle.check_summary(None), bundle.summary());
        let unchanged = bundle.check_summary(Some(false));
        assert_eq!(unchanged["admission"], "local_developer");
        assert_eq!(unchanged["main_splash_changed_from_saved"], false);
        assert!(unchanged["hint"].as_str().unwrap().contains("reapply"));
        let edited = bundle.check_summary(Some(true));
        assert_eq!(edited["main_splash_changed_from_saved"], true);
        assert!(edited.get("hint").is_none());
    }

    #[test]
    fn creator_copy_preserves_the_admitted_tree_and_manifest() {
        let home = crate::app_storage::tests::Scratch::new("studio-project-copy");
        let source = home.0.join("source");
        fixture(&source, |_| {});
        std::fs::create_dir_all(source.join("icons/dark")).unwrap();
        std::fs::write(source.join("icons/dark/app.png"), [0, 1, 2, 255]).unwrap();
        let original = admit_snapshot(source, owner(), tag(), None).unwrap();
        let copy = home.0.join("copy");
        std::fs::create_dir(&copy).unwrap();
        copy_creator_files(&original.root, &copy).unwrap();
        assert_eq!(
            octosense_app_policy::digest_dir(&copy).unwrap(),
            original.digest
        );
        for name in ["main.splash", "manifest.json", "icons/dark/app.png"] {
            assert_eq!(
                std::fs::read(copy.join(name)).unwrap(),
                std::fs::read(original.root.join(name)).unwrap()
            );
        }
    }

    #[test]
    fn creator_copy_rejects_links_and_unsupported_nested_files() {
        let home = crate::app_storage::tests::Scratch::new("studio-project-link");
        let src = home.0.join("src");
        fixture(&src, |_| {});
        std::os::unix::fs::symlink("main.splash", src.join("link")).unwrap();
        let copy = home.0.join("copy");
        std::fs::create_dir(&copy).unwrap();
        assert!(copy_creator_files(&src, &copy).is_err());
        let nested = home.0.join("nested");
        std::fs::create_dir_all(nested.join("assets")).unwrap();
        std::fs::write(nested.join("assets/x.wasm"), b"x").unwrap();
        let error = copy_creator_files(&nested, &copy).unwrap_err();
        assert!(error.contains("WebAssembly"), "{error}");
    }

    /// Studio bundles carry no WebAssembly: a `.wasm` file is refused while
    /// the bundle is copied, and a manifest that pins shared components is
    /// refused at admission (ADR 0014 components are App Hub's to admit).
    #[test]
    fn wasm_files_and_shared_components_are_refused() {
        let home = crate::app_storage::tests::Scratch::new("studio-wasm");
        let author = home.0.join("author");
        fixture(&author, |_| {});
        std::fs::create_dir(author.join("fns")).unwrap();
        std::fs::write(author.join("fns/tool.WASM"), b"\0asm\x0d\0\x01\0").unwrap();
        let snapshot = home.0.join("copy");
        std::fs::create_dir(&snapshot).unwrap();
        let scope = Workspace::open(&home.0, None).unwrap();
        let error = scope
            .copy_bundle("author", &snapshot, MAX_FILES, MAX_BYTES, MAX_FILE_BYTES)
            .unwrap_err();
        assert!(error.contains("WebAssembly"), "{error}");

        let pinned = home.0.join("pinned");
        fixture(&pinned, |m| {
            m["components"] = json!([{"as": "md", "id": "org.example.markdown", "version": "1.0.0", "blake3": "0".repeat(64)}]);
        });
        let error = admit_snapshot(pinned, owner(), tag(), None).err().expect("components refused");
        assert!(error.contains("components"), "{error}");
        let empty = home.0.join("empty");
        fixture(&empty, |m| {
            m["components"] = json!([]);
        });
        admit_snapshot(empty, owner(), tag(), None).unwrap();
    }
    /// A receipt whose developer grant has ended is removed with its snapshot
    /// and never counts toward the install cap; other files are left alone.
    #[test]
    fn dead_receipts_are_reaped_and_do_not_count() {
        let home = crate::app_storage::tests::Scratch::new("studio-reap");
        let root = home.0.join("studio");
        let receipts = root.join("installed");
        std::fs::create_dir_all(&receipts).unwrap();
        let snapshot = uuid::Uuid::new_v4().to_string();
        std::fs::create_dir_all(root.join("bundles").join(&snapshot)).unwrap();
        let dead = Receipt {
            owner: owner(),
            profile_id: "gone-profile".into(),
            since: 1,
            snapshot: snapshot.clone(),
            digest: "d".repeat(64),
            manifest: "{}".into(),
            creator: false,
        };
        std::fs::write(receipts.join("dev.studio.old.json"), serde_json::to_vec(&dead).unwrap()).unwrap();
        std::fs::write(receipts.join("notes.txt"), b"kept").unwrap();
        assert_eq!(reap_dead_receipts(&receipts, &root).unwrap(), 0);
        assert!(!receipts.join("dev.studio.old.json").exists());
        assert!(!root.join("bundles").join(&snapshot).exists());
        assert!(receipts.join("notes.txt").exists());
    }
    #[test]
    fn staging_is_bounded_confined_and_never_stamps_author_source() {
        let home = crate::app_storage::tests::Scratch::new("studio-bundle");
        let author = home.0.join("author");
        fixture(&author, |_| {});
        let original = std::fs::read(author.join("manifest.json")).unwrap();
        let snapshot = home.0.join("copy");
        std::fs::create_dir(&snapshot).unwrap();
        let scope = Workspace::open(&home.0, None).unwrap();
        scope
            .copy_bundle("author", &snapshot, MAX_FILES, MAX_BYTES, MAX_FILE_BYTES)
            .unwrap();
        let bundle = admit_snapshot(snapshot, owner(), tag(), None).unwrap();
        assert_eq!(
            std::fs::read(author.join("manifest.json")).unwrap(),
            original
        );
        assert_ne!(bundle.digest, "pending");
        assert!(bundle.policy.hosts.is_empty());
        assert_eq!(bundle.policy.storage_bytes, 1024 * 1024);
        let manifest = std::fs::read_to_string(bundle.root.join("manifest.json")).unwrap();
        std::fs::write(bundle.root.join("main.splash"), "different").unwrap();
        assert!(admit_snapshot(
            bundle.root.clone(),
            owner(),
            tag(),
            Some((&bundle.digest, &manifest))
        )
        .is_err());
        assert!(scope
            .copy_bundle("../escape", &home.0.join("never"), 10, 1024, 1024)
            .is_err());
        let tiny = home.0.join("tiny");
        std::fs::create_dir(&tiny).unwrap();
        assert!(scope.copy_bundle("author", &tiny, 10, 1, 1).is_err());
    }
    /// `data/<id>` belongs to the owner recorded beside it: the same owner
    /// keeps its entries, another conversation claiming the id starts empty.
    #[test]
    fn another_owners_data_is_wiped_when_the_id_is_claimed() {
        let home = crate::app_storage::tests::Scratch::new("studio-claim");
        let root = home.0.join("studio");
        let first = claim_data(&root, "dev.studio.planner", &owner()).unwrap();
        std::fs::write(first.join("tasks.json"), b"[1]").unwrap();
        claim_data(&root, "dev.studio.planner", &owner()).unwrap();
        assert!(first.join("tasks.json").exists());
        let mut other = owner();
        other.session = "another-session".into();
        let second = claim_data(&root, "dev.studio.planner", &other).unwrap();
        assert_eq!(first, second);
        assert!(!second.join("tasks.json").exists());
        let marker: Owner = serde_json::from_slice(
            &std::fs::read(data_owner_file(&root, "dev.studio.planner")).unwrap(),
        )
        .unwrap();
        assert_eq!(marker, other);
    }
    /// `studio.uninstall` is the owner's alone and removes the receipt, the
    /// snapshot, the data folder and the owner record.
    #[test]
    fn uninstall_is_owner_only_and_removes_receipt_snapshot_and_data() {
        let home = crate::app_storage::tests::Scratch::new("studio-uninstall");
        let root = home.0.join("studio");
        let receipts = root.join("installed");
        std::fs::create_dir_all(&receipts).unwrap();
        let snapshot = uuid::Uuid::new_v4().to_string();
        std::fs::create_dir_all(root.join("bundles").join(&snapshot)).unwrap();
        let receipt = Receipt {
            owner: owner(),
            profile_id: "test-profile".into(),
            since: 1,
            snapshot: snapshot.clone(),
            digest: "d".repeat(64),
            manifest: "{}".into(),
            creator: false,
        };
        std::fs::write(receipts.join("dev.studio.planner.json"), serde_json::to_vec(&receipt).unwrap()).unwrap();
        let data = claim_data(&root, "dev.studio.planner", &owner()).unwrap();
        std::fs::write(data.join("tasks.json"), b"[1]").unwrap();
        let mut other = owner();
        other.session = "another-session".into();
        assert!(uninstall_at(&root, "dev.studio.planner", &other).is_err());
        assert!(receipts.join("dev.studio.planner.json").exists());
        assert!(uninstall_at(&root, "dev.studio.missing", &owner()).is_err());
        uninstall_at(&root, "dev.studio.planner", &owner()).unwrap();
        assert!(!receipts.join("dev.studio.planner.json").exists());
        assert!(!root.join("bundles").join(&snapshot).exists());
        assert!(!data.exists());
        assert!(!data_owner_file(&root, "dev.studio.planner").exists());
    }
    /// An offline screen names no URL and no `{{assets}}` route, as written;
    /// an app's name fits a launcher tile.
    #[test]
    fn urls_assets_routes_and_long_names_are_refused() {
        let home = crate::app_storage::tests::Scratch::new("studio-offline");
        let url = home.0.join("url");
        fixture(&url, |_| {});
        std::fs::write(url.join("main.splash"), "View{Image{source: \"https://example.invalid/a.png\"}}").unwrap();
        let error = admit_snapshot(url, owner(), tag(), None).err().expect("URL refused");
        assert!(error.contains("URL"), "{error}");
        let assets = home.0.join("assets");
        fixture(&assets, |_| {});
        std::fs::write(assets.join("main.splash"), "View{Image{source: \"{{assets}}/a.png\"}}").unwrap();
        assert!(admit_snapshot(assets, owner(), tag(), None).is_err());
        let long = home.0.join("long");
        fixture(&long, |m| m["name"] = json!("N".repeat(65)));
        let error = admit_snapshot(long, owner(), tag(), None).err().expect("name refused");
        assert!(error.contains("64"), "{error}");
        let fine = home.0.join("fine");
        fixture(&fine, |m| m["name"] = json!("计划".repeat(32)));
        admit_snapshot(fine, owner(), tag(), None).unwrap();
    }
    #[test]
    fn local_admission_cannot_claim_system_ids_publishers_network_or_agents() {
        for change in 0..4 {
            let home = crate::app_storage::tests::Scratch::new("studio-refusal");
            fixture(&home.0, |m| match change {
                0 => m["id"] = json!("os.mail"),
                1 => m["integrity"]["signature"] = json!({"key_id":"fake","value":"fake"}),
                2 => m["capabilities"] = json!(["storage", "net"]),
                _ => m["storage"] = json!({"accounts":true}),
            });
            assert!(admit_snapshot(home.0.clone(), owner(), tag(), None).is_err());
        }
    }
    #[test]
    fn snapshot_refuses_symlinks_and_owner_includes_account_and_context() {
        let home = crate::app_storage::tests::Scratch::new("studio-links");
        fixture(&home.0.join("author"), |_| {});
        std::os::unix::fs::symlink("/etc/hosts", home.0.join("author/link")).unwrap();
        let target = home.0.join("copy");
        std::fs::create_dir(&target).unwrap();
        let scope = Workspace::open(&home.0, None).unwrap();
        assert!(scope
            .copy_bundle("author", &target, MAX_FILES, MAX_BYTES, MAX_FILE_BYTES)
            .is_err());
        let a = owner();
        let mut b = a.clone();
        b.context = Some("other".into());
        assert_ne!(owner_key(&a), owner_key(&b));
        b = a.clone();
        b.account = Some("other-account".into());
        assert_ne!(owner_key(&a), owner_key(&b));
        b = a.clone();
        b.session = "different-peer".into();
        assert_ne!(owner_key(&a), owner_key(&b));
    }

    #[test]
    fn pre_eval_lint_requires_the_render_target_to_own_its_handler() {
        for view in [
            r#"panel := View{Label{text: "on_render: || {}"}}"#,
            "panel := SolidView{ /* on_render: || {} */ }",
            "panel := RoundedView{ScrollYView{on_render: || { Label{text: \"row\"} }}}",
        ] {
            let source = format!(
                "fn refresh() {{ ui.panel.render() }}\nView{{ {view} ButtonFlat{{on_click: || refresh()}} }}"
            );
            let error = lint_splash_source(&source, true).expect_err("refresh would abort at runtime");
            assert!(error.contains("ui.panel.render()") && error.contains("on_render"), "{error}");
        }
    }

    #[test]
    fn pre_eval_lint_accepts_live_views_and_leaves_ambiguous_calls_to_the_runtime() {
        for source in [
            "View{panel := RoundedView{on_render: || { Label{text: \"ok\"} }} ButtonFlat{on_click: || ui.panel.render()}}",
            "fn update(){ ui.panel.render() } View{panel := ScrollYView{on_render: || {}}}",
            "fn update(){ ui.panel.render() } View{panel := CustomPanel{}}",
            "fn update(){ ui.panel.render() } View{panel := View{} panel := View{on_render: || {}}}",
            "fn update(){ ui.external.render() } View{panel := View{}}",
            "fn update(){ other.ui.panel.render() } View{panel := View{}}",
            "View{panel := View{} Label{text: \"ui.panel.render()\"}} // ui.panel.render()",
            "View{panel := View{}} /* ui.panel.render() */",
            "View{panel := View{} ButtonFlat{on_click: || ui.panel.set_text(\"ok\")}}",
        ] {
            lint_splash_source(source, true).unwrap_or_else(|e| panic!("{source}: {e}"));
        }
    }

    #[test]
    fn authored_label_wrap_catches_populated_rows_without_blocking_saved_projects() {
        let source = r#"ScrollYView{on_render: || {
            for t in tasks {
                Label{width: Fill height: Fit flow: Right wrap: true text: t.title}
            }
        }}"#;
        let error = lint_authored_source(source).expect_err("first row would fail at runtime");
        assert!(error.contains("Label") && error.contains("flow: Flow.Right { wrap: true }"));
        // Old projects and installed receipts use snapshot admission directly.
        lint_splash_source(source, true).unwrap();
        lint_splash_source(source, false).unwrap();
        lint_authored_source(&source.replace("Right wrap: true", "Flow.Right { wrap: true }")).unwrap();
        assert!(lint_authored_source("Label { wrap /* misplaced */ : false }").is_err());
    }

    #[test]
    fn lint_authored_source_batches_multiple_static_issues_in_one_call() {
        let broken = r#"
let ok = #x2f7d4e
let active = true
fn update() {
    ui.hero.render()
    ui.filterAll.set_text("All")
}
SolidView{width: Fill height: Fill flow: Down draw_bg: {color: #xffffff}
    hero := RoundedView{width: Fill height: 120
        Label{text: "Hero" draw_text: {color: active ? #x111111 : #x555555}}
    }
    View{width: Fill height: Fit flow: Down}
        Label{text: "Title"}
    View{width: Fill height: Fit flow: Right}
        ButtonFlat{text: "Add" on_click: || update()}
}
"#;
        let err = lint_authored_source_with_id(broken, Some("dev.studio.expected"), "dev.studio.wrong")
            .expect_err("multiple static defects");
        assert!(err.contains("static issues (fix all before rechecking)"), "{err}");
        assert!(err.contains("Use the assigned Studio project ID"), "expected manifest id mismatch: {err}");
        assert!(err.contains("main.splash:12:"), "expected first premature closure: {err}");
        assert!(err.contains("main.splash:14:"), "expected second premature closure: {err}");
        assert!(err.contains("'ok' is a reserved Splash keyword"), "expected reserved keyword: {err}");
        assert!(err.contains("use '+:' (not ':') to override Splash draw blocks"), "expected draw block lint: {err}");
        assert!(err.contains("does not support the '? :' ternary operator"), "expected ternary lint: {err}");
        assert!(err.contains("ui.filterAll references an undeclared widget ID"), "expected undeclared ui target: {err}");
        assert!(err.contains("ui.hero.render() would stop the handler"), "expected render target lint: {err}");

        let clean = r#"
let active = true
SolidView{width: Fill height: Fill flow: Down draw_bg +: {color: #xffffff}
    Label{text: "Question? Yes: ok" draw_text +: {color: if active { #x111111 } else { #x555555 }}}
}
"#;
        lint_authored_source(clean).unwrap();
    }

    #[test]
    fn lint_authored_source_catches_unsupported_methods_fonts_widget_wrap_and_js_interpolation() {
        let broken = r#"
fn search(items, q) {
    items.sort(|a, b| a - b)
    let low = q.to_lowercase()
    if items[0].contains(low) { items.insert(0, low) }
}
SolidView{width: Fill height: Fill flow: Down
    View{width: Fill height: Fit flow: Right wrap: true
        Label{text: "${items.len()} places" draw_text +: {color: #x0f172a text_style: theme.font_med{font_size: 16}}}
    }
}
"#;
        let err = lint_authored_source(broken).expect_err("complex-app Splash traps");
        assert!(err.contains("unsupported Splash array method(s)"), "{err}");
        assert!(err.contains(".sort()"), "{err}");
        assert!(err.contains(".insert()"), "{err}");
        assert!(err.contains("unsupported Splash string method(s)"), "{err}");
        assert!(err.contains(".to_lowercase()"), "{err}");
        assert!(err.contains(".contains()"), "{err}");
        assert!(err.contains("invalid font style theme.font_med"), "{err}");
        assert!(err.contains("Splash strings do not interpolate '${...}'"), "{err}");
        assert!(err.contains("View has no direct wrap property"), "{err}");

        let fixed = r#"
fn matches_q(hay, q) {
    try { regex(q, "i").test(hay) } catch { hay.search(q) >= 0 }
}
SolidView{width: Fill height: Fill flow: Down
    View{width: Fill height: Fit flow: Flow.Right { wrap: true }
        Label{text: "" + 6 + " places" draw_text +: {color: #x0f172a text_style: theme.font_bold{font_size: 16}}}
    }
}
"#;
        lint_authored_source(fixed).unwrap();
    }

    #[test]
    fn authored_label_wrap_ignores_unrelated_fields_and_shadowed_names() {
        for source in [
            r#"Label{text: "Label{wrap: true}" /* wrap: false */}"#,
            "Label{ // wrap: true\n text: item.wrap }",
            "Label{flow: Flow.Right{wrap: true} text: title}",
            "View{wrap := Label{text: title}}",
            "Label{flow.wrap: true}",
            "Theme.Label{wrap: true}",
            "let Label = CustomLabel{} Label{wrap: true}",
            "Label{text: title} Row{wrap: true}",
        ] {
            lint_authored_source(source).unwrap_or_else(|e| panic!("{source}: {e}"));
        }
    }

    const COUNTER: &str = r#"
let count = 0
fn load() {
    if fs.exists("state.json") {
        let saved = fs.read("state.json").parse_json()
        if saved != nil && saved.count != nil { count = saved.count }
    }
    ui.total.set_text("" + count)
}
fn update() {
    fs.write("state.json", {count: count}.to_json())
    ui.total.set_text("" + count)
}
fn increment() { count += 1; update() }
fn reset_count() { count = 0; update() }
start_timeout(0.05, || load())
View{
    total := Label{text: "" + count}
    ButtonFlat{text: "Add one" on_click: || increment()}
    ButtonFlat{text: "Reset" on_click: || reset_count()}
}
"#;

    #[test]
    fn deferred_restore_requires_refreshing_the_bound_label() {
        let stale = COUNTER.replacen("ui.total.set_text(\"\" + count)", "/* ui.total.render() */", 1);
        let renamed = stale.replace("load", "restore").replace("total", "display").replace("count", "score");
        for (script, loader, id, state) in [
            (stale, "load", "total", "count"),
            (renamed, "restore", "display", "score"),
        ] {
            let error = lint_deferred_restore(&script).expect_err("restored value would be invisible");
            assert!(error.contains(loader) && error.contains(&format!("ui.{id}.set_text"))
                && error.contains(state), "{error}");
            // An old project or an installed receipt remains accessible for repair.
            lint_splash_source(&script, true).unwrap();
            lint_splash_source(&script, false).unwrap();
        }
    }

    #[test]
    fn deferred_restore_leaves_helpers_and_unrelated_state_alone() {
        let stale = COUNTER.replacen("ui.total.set_text(\"\" + count)", "", 1);
        for valid in [
            COUNTER.to_owned(),
            COUNTER.replacen("ui.total.set_text(\"\" + count)", "update()", 1),
            stale.replace("|| load()", "|| { load(); update() }"),
            stale.replace("count = saved.count", "let other = saved.count"),
            stale.replace("count = saved.count", "let count = saved.count"),
            stale.replace("count = saved.count", "other.count = saved.count"),
            stale.replace("total := Label", "total := Label{text: \"Duplicate\"} total := Label"),
            stale.replace("start_timeout(0.05, || load())", "start_timeout(0.05, || load())\nstart_timeout(0.10, || update())"),
            stale.replace("total := Label", "total := TextInput"),
            stale.replace("start_timeout(0.05, || load())", "// start_timeout(0.05, || load())"),
            include_str!("studio_skill/template/main.splash").to_owned(),
        ] {
            lint_deferred_restore(&valid).unwrap_or_else(|e| panic!("{valid}: {e}"));
        }
    }

    #[test]
    fn deferred_restore_updates_the_label_before_the_first_action() {
        use makepad_widgets::{makepad_platform::makepad_script_std::handle_script_tasks, *};
        let jail = crate::app_storage::tests::Scratch::new("studio-restored-label");
        let state = jail.0.join("state.json");
        std::fs::write(&state, r#"{"count":7}"#).unwrap();
        let mut cx = Cx::new(Box::new(|_, _| {}));
        let root = cx.with_vm(|vm| {
            makepad_widgets::script_mod(vm);
            let value = script_eval!(vm, { use mod.widgets.* View { card := Splash{} } });
            WidgetRef::script_from_value(vm, value)
        });
        widget_tree::set_ui_root(&mut cx, &root);
        let card = root.splash(&cx, ids!(card));
        card.set_sandbox_dir(&mut cx, Some(jail.0.clone()));
        card.set_text(&mut cx, COUNTER);
        let label = root.label(&cx, ids!(total));
        assert_eq!(label.text(), "0");
        // Dispatch the actual deferred load without a wall-clock wait or a GPU.
        let timer = cx.script_data.timers.timers.pop().unwrap();
        let hooks = cx.script_data.timers.dispatch_hooks.clone();
        assert!(hooks.iter().any(|hook| hook(&mut cx, &timer, ScriptValue::NIL)));
        handle_script_tasks(&mut cx);
        assert_eq!(label.text(), "7");
        for (action, expected) in [(id!(increment), "8"), (id!(reset_count), "0")] {
            assert!(card.call_script_fn(&mut cx, action, &[]));
            handle_script_tasks(&mut cx);
            assert_eq!(label.text(), expected);
            let stored: Value = serde_json::from_slice(&std::fs::read(&state).unwrap()).unwrap();
            assert_eq!(stored["count"].to_string(), expected);
        }
    }

    #[test]
    fn render_lint_does_not_hide_unchanged_installed_apps() {
        let home = crate::app_storage::tests::Scratch::new("studio-render-upgrade");
        let dir = home.0.join("installed");
        fixture(&dir, |_| {});
        // The earlier release admitted this unused callback. Recreate its receipt.
        let script = "fn old() { ui.panel.render() } View{panel := View{}}";
        std::fs::write(dir.join("main.splash"), script).unwrap();
        let digest = octosense_app_policy::digest_dir(&dir).unwrap();
        let path = dir.join("manifest.json");
        let mut json: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        json["integrity"]["bundle_blake3"] = json!(digest);
        let manifest = serde_json::to_string_pretty(&json).unwrap();
        std::fs::write(path, &manifest).unwrap();
        let receipt = Some((digest.as_str(), manifest.as_str()));
        let installed = admit_snapshot(dir.clone(), owner(), tag(), receipt)
            .expect("a new authoring lint must not remove an installed app");
        assert_eq!(installed.id, "dev.studio.planner");
        let error = admit_snapshot(dir.clone(), owner(), tag(), None)
            .err()
            .expect("new submissions must still fix broken render calls");
        assert!(error.contains("on_render"), "{error}");
        std::fs::write(dir.join("main.splash"), "View{}").unwrap();
        let error = admit_snapshot(dir, owner(), tag(), receipt)
            .err()
            .expect("changed snapshots must still fail integrity checks");
        assert!(error.contains("changed after admission"), "{error}");
    }

    #[test]
    fn unexpected_closing_brace_points_back_to_a_closed_view_with_indented_children() {
        let broken = r#"SolidView{
    View{flow: Right} // stray brace
        add := ButtonFlat{text: "Add }"}
        ButtonFlat{text: "Clear"}
    }
    View{}
}"#;
        let reason = lint_splash_source(broken, true).unwrap_err();
        assert_eq!(reason.lines().next(), Some("main.splash: unexpected closing '}' on line 7"));
        assert!(reason.contains("indented children (line 2)"), "{reason}");
        lint_splash_source(&broken.replace("Right}", "Right"), true).unwrap();

        // One retry closed both the entry form and the list row prematurely.
        let two = "View{flow: Down}\n    name := TextInput{}\n}\nView{flow: Right}\n    View{}\n}";
        let reason = scrub_splash(&format!("SolidView{{\n{two}")).unwrap_err();
        assert!(reason.contains("line 2") && reason.contains("line 5"), "{reason}");
    }

    #[test]
    fn unexpected_closing_brace_also_hints_when_a_later_close_was_deleted() {
        let broken = "View{flow: Down}\n    Label{}\nView{flow: Right}\n    ButtonFlat{}\n}";
        let reason = scrub_splash(broken).unwrap_err();
        assert!(reason.contains("line 1") && reason.contains("line 3"), "{reason}");
    }

    #[test]
    fn unexpected_closing_brace_does_not_blame_siblings_comments_or_literals() {
        let valid = r#"SolidView{
    View{flow: Right}
    Label{text: "View{flow: Down}"}
    /* View{flow: Right}
        Label{}
    } */
    View{flow: Down align: Align{y: 0.5}
        Label{text: "}"}
    }
}"#;
        lint_splash_source(valid, true).unwrap();
        assert_eq!(scrub_splash(&format!("{valid}\n}}")).unwrap_err(),
            "main.splash: unexpected closing '}' on line 11");
    }

    #[test]
    fn pre_eval_lint_catches_unbalanced_braces_non_splash_syntax_and_shader_vars() {
        let home = crate::app_storage::tests::Scratch::new("studio-lint");
        for (name, bad_source, needle) in [
            ("unbalanced", "SolidView{Label{text: \"hi\"}", "unclosed '{'"),
            ("swiftui", "struct ContentView { VStack { Label{text: \"x\"} } }", "struct"),
            ("modifier", "SolidView{Label{text: \"x\"}.padding(8)}", ".padding("),
            (
                "shader_var",
                "View{show_bg: true draw_bg +: { pixel: fn() { let r = if ui_apple { 12.0 } else { 4.0 }\n return #x007aff } }}",
                "uniform(",
            ),
            (
                "shader_theme",
                "View{show_bg: true draw_bg +: { pixel: fn() { return theme.color_bg_app } }}",
                "uniform(",
            ),
        ] {
            let dir = home.0.join(name);
            fixture(&dir, |_| {});
            std::fs::write(dir.join("main.splash"), bad_source).unwrap();
            let err = admit_snapshot(dir, owner(), tag(), None)
                .err()
                .expect("bad source must be refused");
            assert!(err.contains(needle), "{name}: expected '{needle}' in '{err}'");
        }

        // Valid Splash using uniform(...) and self.ui_apple inside pixel: fn(),
        // plus braces and SwiftUI words inside string literals, must pass!
        let good = home.0.join("good_shader");
        fixture(&good, |_| {});
        std::fs::write(
            good.join("main.splash"),
            r#"
let ui_apple = try { theme.ui_apple == true } catch { false }
let note = "VStack { struct import .padding(8) }"
View{show_bg: true draw_bg +: {
    r: uniform(if ui_apple { 14.0 } else { 8.0 })
    ui_apple: uniform(1.0)
    pixel: fn() {
        let sdf = Sdf2d.viewport(self.pos * self.rect_size)
        sdf.box(0.0, 0.0, self.rect_size.x, self.rect_size.y, self.r * self.ui_apple)
        sdf.fill(#x007aff)
        return sdf.result
    }
}}
"#,
        )
        .unwrap();
        admit_snapshot(good, owner(), tag(), None).unwrap();
    }

    #[test]
    fn authored_lints_accept_every_shipped_studio_template_and_bundle() {
        let sources: &[(&str, &str)] = &[
            ("starter", include_str!("studio_skill/template/main.splash")),
            ("auraflow", include_str!("../studio_app/bundles/auraflow.splash")),
            ("parislumiere", include_str!("../studio_app/bundles/parislumiere.splash")),
            ("pulsewire", include_str!("../studio_app/bundles/pulsewire.splash")),
            ("skypulse", include_str!("../studio_app/bundles/skypulse.splash")),
            ("wanderatlas", include_str!("../studio_app/bundles/wanderatlas.splash")),
        ];
        for (name, src) in sources {
            lint_splash_source(src, true)
                .unwrap_or_else(|e| panic!("{name} failed lint_splash_source: {e}"));
            lint_authored_source(src)
                .unwrap_or_else(|e| panic!("{name} failed lint_authored_source: {e}"));
        }
    }

    #[test]
    fn authored_lints_catch_balanced_premature_container_close() {
        // Balanced braces where the model deleted trailing '}'s instead of
        // opening the container around its indented children.
        let broken = r#"SolidView{width: Fill height: Fill flow: Down
    RoundedView{width: Fill height: Fit flow: Right spacing: 8
        View{width: Fill height: Fit flow: Down spacing: 4}
            Label{text: "Coffee"}
            Label{text: "$4.25"}
        ButtonFlat{text: "Delete"}
    }
}"#;
        let err = lint_authored_source(broken).unwrap_err();
        assert!(err.starts_with("main.splash:3: View has flow: but closes '}' on the same line"), "{err}");
        assert!(err.contains("line 4"), "{err}");

        let broken_rounded = "SolidView{flow: Down\n    card := RoundedView{flow: Right}\n        Label{text: \"x\"}\n}";
        let err = lint_authored_source(broken_rounded).unwrap_err();
        assert!(err.contains("RoundedView has flow: but closes '}'"), "{err}");

        // Empty divider/spacer without `flow:` and same-indent siblings must pass.
        let ok = r#"SolidView{width: Fill height: Fill flow: Down
    View{width: Fill height: 1}
        Label{text: "after spacer"}
    View{flow: Right}
    Label{text: "sibling"}
}"#;
        lint_authored_source(ok).unwrap();
    }

    #[test]
    fn authored_lints_catch_invalid_pixel_shaders_and_allow_valid_draw_bg() {
        let wrong_arity = "RoundedView{draw_bg +: { pixel: fn(x, y) { return #x007aff } }}";
        let err = lint_authored_source(wrong_arity).unwrap_err();
        assert!(err.contains("takes no parameters"), "{err}");

        let direct_on_widget = "RoundedView{width: Fill height: 120 pixel: fn() { return #x007aff }}";
        let err = lint_authored_source(direct_on_widget).unwrap_err();
        assert!(err.contains("must be inside draw_bg"), "{err}");

        let script_call = "RoundedView{draw_bg +: { pixel: fn() { let t = time_now()\n return #x007aff } }}";
        let err = lint_authored_source(script_call).unwrap_err();
        assert!(err.contains("time_now()"), "{err}");

        let script_obj = "RoundedView{draw_bg +: { pixel: fn() { let s = fs.read(\"a\")\n return #x007aff } }}";
        let err = lint_authored_source(script_obj).unwrap_err();
        assert!(err.contains("fs.*"), "{err}");

        let valid = "RoundedView{show_bg: true draw_bg +: { glow: uniform(0.5) pixel: fn() { return mix(#x112233, #x445566, self.glow) } }}";
        lint_authored_source(valid).unwrap();
    }

    #[test]
    fn authored_lints_catch_reserved_bindings_unsupported_widgets_and_undeclared_ui_targets() {
        let reserved_let = "let ok = true\nView{Label{text: \"hi\"}}";
        let err = lint_authored_source(reserved_let).unwrap_err();
        assert!(err.contains("'ok' is a reserved Splash keyword"), "{err}");

        let reserved_fn = "fn ok(){ return 1 }\nView{Label{text: \"hi\"}}";
        assert!(lint_authored_source(reserved_fn).unwrap_err().contains("reserved Splash keyword"));

        // Object fields named `ok` are fine.
        lint_authored_source("let res = { ok: true }\nView{Label{text: \"hi\"}}").unwrap();

        for (widget, expected_hint) in [
            ("Stack", "Overlay"),
            ("Divider", "Hr"),
            ("ProgressBar", "Slider"),
            ("ListView", "ScrollYView"),
            ("TabBar", "ButtonFlat"),
            ("TextField", "TextInput"),
        ] {
            let src = format!("View{{{widget}{{}}}}");
            let err = lint_authored_source(&src).unwrap_err();
            assert!(err.contains(widget) && err.contains(expected_hint), "{widget}: {err}");
        }
        // Locally defined wrapper reusing a name must pass.
        lint_authored_source("let Divider = Hr{height: 1}\nView{Divider{}}").unwrap();

        let missing_root = "let x = 42\nfn helper(){ return x }";
        assert!(lint_authored_source(missing_root).unwrap_err().contains("missing root widget"));

        let missing_ui = r#"
fn add(){ ui.task_count.set_text("1") }
View{
    count_label := Label{text: "0"}
    add_btn := ButtonFlat{text: "Add" on_click: || add()}
}"#;
        let err = lint_authored_source(missing_ui).unwrap_err();
        assert!(err.contains("ui.task_count") && err.contains("count_label"), "{err}");

        // Declared IDs, ui.root, and 2-part ui.redraw() must pass.
        let valid_ui = r#"
fn refresh(){ ui.count_label.set_text("1"); ui.root.set_visible(true); ui.redraw() }
View{
    count_label := Label{text: "0"}
    ButtonFlat{text: "Go" on_click: || refresh()}
}"#;
        lint_authored_source(valid_ui).unwrap();

        let ui_prefixed_decl = r#"
fn refresh(){ ui.review_box.render() }
SolidView{width: Fill height: Fill
    ui.review_box := View{width: Fill height: Fit on_render: || { Label{text: "ok"} }}
}"#;
        let err = lint_authored_source(ui_prefixed_decl).unwrap_err();
        assert!(err.contains("review_box := Widget") && err.contains("ui.review_box :="), "{err}");
    }

    #[test]
    fn authored_lints_catch_scroll_inside_fit_static_branch_and_conditional_render() {
        let scroll_in_fit = r#"
SolidView{width: Fill height: Fill flow: Down
    View{width: Fill height: Fit flow: Down
        list := ScrollYView{width: Fill height: Fill on_render: || { Label{text: "row"} }}
    }
}"#;
        let err = lint_authored_source(scroll_in_fit).unwrap_err();
        assert!(err.contains("ScrollYView with height: Fill") && err.contains("height: Fit"), "{err}");

        let static_tab_switch = r#"
let tab = "discover"
fn set_tab(t){ tab = t }
SolidView{width: Fill height: Fill flow: Down
    ButtonFlat{text: "Saved" on_click: || set_tab("saved")}
    if tab == "discover" {
        View{width: Fill height: Fill Label{text: "Discover"}}
    } else {
        detail := View{width: Fill height: Fill on_render: || { Label{text: "Detail"} }}
    }
}"#;
        let err = lint_authored_source(static_tab_switch).unwrap_err();
        assert!(err.contains("if tab") && err.contains("on_render"), "{err}");

        let conditional_render_target = r#"
let tab = "discover"
fn refresh(){ ui.detail.render() }
SolidView{width: Fill height: Fill flow: Down
    body := ScrollYView{width: Fill height: Fill flow: Down on_render: || {
        if tab == "detail" {
            detail := View{width: Fill height: Fit on_render: || { Label{text: "Detail"} }}
        } else {
            Label{text: "Discover"}
        }
    }}
}"#;
        let err = lint_authored_source(conditional_render_target).unwrap_err();
        assert!(err.contains("ui.detail.render()") && err.contains("ui.body.render()"), "{err}");

        // Valid multi-screen pattern: header + single body ScrollYView with on_render and property `if`.
        let valid_multi_screen = r#"
let tab = "discover"
let ui_apple = false
fn set_tab(t){ tab = t; ui.header.render(); ui.body.render() }
SolidView{width: Fill height: Fill flow: Down
    header := View{width: Fill height: Fit flow: Right on_render: || {
        ButtonFlat{text: if tab == "discover" { "Discover *" } else { "Discover" } on_click: || set_tab("discover")}
    }}
    body := ScrollYView{width: Fill height: Fill flow: Down on_render: || {
        if tab == "discover" {
            Label{text: "Discover"}
        } elif tab == "saved" {
            Label{text: "Saved"}
        } else {
            Label{text: "Detail"}
        }
    }}
}"#;
        lint_authored_source(valid_multi_screen).unwrap();

        let bad_props = r#"
let item = {id: 1 name: "Ramen"}
App{width: Fill height: Fill
    TextInput{id: search_in placeholder: "Search"}
    ButtonFlat{text: "Go" on_tap: || {}}
}"#;
        let err = lint_authored_source(bad_props).unwrap_err();
        assert!(err.contains("'App' is not a supported Splash widget"), "{err}");
        assert!(err.contains("has no `id:` property"), "{err}");
        assert!(err.contains("empty_text"), "{err}");
        assert!(err.contains("on_click"), "{err}");

        let nested_unclosed = "SolidView{\n    View{\n        Label{text: \"hi\"}\n";
        let err = lint_authored_source(nested_unclosed).unwrap_err();
        assert!(err.contains("unclosed '{'") && err.contains("line 2") && err.contains("line 1"), "{err}");
    }

    #[test]
    fn authored_lints_reject_ui_calls_directly_inside_on_render_or_static_body() {
        let ui_in_render = r#"
let q = ""
SolidView{width: Fill height: Fill
    search := TextInput{width: Fill height: 44}
    body := ScrollYView{width: Fill height: Fill on_render: || {
        if q != ui.search.text() { q = ui.search.text() }
        Label{text: q}
    }}
}"#;
        let err = lint_authored_source(ui_in_render).unwrap_err();
        assert!(err.contains("ui.search.text") && err.contains("on_render"), "{err}");

        // Logical `||` inside `on_render` must not fool the unbraced-closure detector.
        let ui_after_logical_or = r#"
let q = ""
SolidView{width: Fill height: Fill
    search := TextInput{width: Fill height: 44}
    body := ScrollYView{width: Fill height: Fill on_render: || {
        if q == "" || ui.search.text() == "" { Label{text: "all"} }
    }}
}"#;
        let err = lint_authored_source(ui_after_logical_or).unwrap_err();
        assert!(err.contains("ui.search.text") && err.contains("on_render"), "{err}");

        // Next widget property after an unbraced callback still catches direct `ui.*`.
        let ui_on_next_prop = r#"
fn noop(){}
SolidView{width: Fill height: Fill
    search := TextInput{width: Fill height: 44}
    body := ScrollYView{width: Fill height: Fill on_render: || {
        ButtonFlat{on_click: || noop() text: ui.search.text()}
    }}
}"#;
        let err = lint_authored_source(ui_on_next_prop).unwrap_err();
        assert!(err.contains("ui.search.text") && err.contains("on_render"), "{err}");

        // Direct `ui.*` during static root widget construction must be rejected.
        let ui_in_static_body = r#"
SolidView{width: Fill height: Fill
    search := TextInput{width: Fill height: 44}
    Label{text: ui.search.text()}
}"#;
        let err = lint_authored_source(ui_in_static_body).unwrap_err();
        assert!(err.contains("ui.search.text") && err.contains("body eval"), "{err}");

        // Valid uses inside fn, braced/unbraced event closures, and start_timeout must pass.
        let valid = r#"
let q = ""
let ready = true
fn load(){ ui.body.render() }
start_timeout(0.05, || ui.body.render())
SolidView{width: Fill height: Fill
    search := TextInput{width: Fill height: 44 on_change: |t| { q = t; ui.body.render() }}
    ButtonFlat{text: "Refresh" on_click: || ui.body.render()}
    body := ScrollYView{width: Fill height: Fill on_render: || {
        Label{text: q}
        ButtonFlat{text: "Reload" on_click: || ui.body.render()}
        ButtonFlat{text: "Cond" on_click: || if ready { ui.body.render() }}
        GestureView{on_tap: |x, y| { ui.body.render() }}
    }}
}"#;
        lint_authored_source(valid).unwrap();
    }
}

struct OpenGuard {
    instance: Option<String>,
    owner: String,
    tag: DevTag,
}
impl Drop for OpenGuard {
    fn drop(&mut self) {
        if let Some(id) = &self.instance {
            let _ = crate::studio::apps::abandon(id, &self.owner, &self.tag);
        }
    }
}
