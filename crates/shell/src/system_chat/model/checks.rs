//! Studio's final answer comes from the scoped host replies, never the
//! agent's narrative, streamed tool labels or a reloaded tool transcript.

use super::{ChatModel, Item, Ordering, Role, Value};
use std::collections::{BTreeMap, HashMap, VecDeque};

#[derive(Clone, Debug)]
enum Check {
    Passed,
    LabelWrap,
    ClosingBrace(u32),
    PrematureContainerClose(u32),
    ShaderError,
    RenderTarget,
    DeferredRestore,
    ReservedName,
    UnsupportedWidget,
    MissingUiTarget,
    VmCheckFailed(Option<u32>),
    OtherFailure,
    Unknown,
}

#[derive(Clone, Debug, Default)]
pub(super) struct BundleChecks {
    total: usize,
    recent: VecDeque<Check>,
    earlier_failures: BTreeMap<&'static str, usize>,
}

impl BundleChecks {
    fn record(&mut self, result: Check) {
        self.total += 1;
        self.recent.push_back(result);
        if self.recent.len() > 6 {
            let category = match self.recent.pop_front() {
                Some(Check::LabelWrap) => "Label wrapping rejected",
                Some(Check::ClosingBrace(_)) => "Unexpected closing brace",
                Some(Check::PrematureContainerClose(_)) => "Container closed before children",
                Some(Check::ShaderError) => "Invalid GPU pixel shader",
                Some(Check::RenderTarget) => "Invalid render() target",
                Some(Check::DeferredRestore) => "Deferred load missed label refresh",
                Some(Check::ReservedName) => "Reserved keyword used as name",
                Some(Check::UnsupportedWidget) => "Unsupported widget name",
                Some(Check::MissingUiTarget) => "Undeclared ui.<id> reference",
                Some(Check::VmCheckFailed(_)) => "Splash VM validation failed",
                Some(Check::OtherFailure) => "Other check failure",
                Some(Check::Unknown) => "No validator result",
                Some(Check::Passed) | None => return,
            };
            *self.earlier_failures.entry(category).or_default() += 1;
        }
    }

    fn summary(&self) -> String {
        if self.total == 0 {
            return "No bundle check result was recorded.".into();
        }
        let omitted = self.total - self.recent.len();
        let mut lines = Vec::new();
        if omitted > 0 {
            for (category, count) in &self.earlier_failures {
                lines.push(format!("Earlier checks — {category} × {count}"));
            }
            lines.push(format!("Showing the last {} of {} checks.", self.recent.len(), self.total));
        }
        for (index, result) in self.recent.iter().enumerate() {
            let status = match result {
                Check::Passed => "Passed.".into(),
                Check::LabelWrap => "Rejected. Label has no direct wrap property.".into(),
                Check::ClosingBrace(line) => format!("Rejected. Unexpected closing brace on line {line}."),
                Check::PrematureContainerClose(line) => format!("Rejected. Container closed before indented children on line {line}."),
                Check::ShaderError => "Rejected. Invalid GPU pixel shader syntax.".into(),
                Check::RenderTarget => "Rejected. render() targeted a view without on_render.".into(),
                Check::DeferredRestore => "Rejected. Deferred saved-state load did not refresh its label.".into(),
                Check::ReservedName => "Rejected. Used a reserved Splash keyword as a name.".into(),
                Check::UnsupportedWidget => "Rejected. Used an unsupported widget name.".into(),
                Check::MissingUiTarget => "Rejected. Handler referenced an undeclared ui.<id> widget.".into(),
                Check::VmCheckFailed(Some(line)) => format!("Rejected. Splash VM validation failed on line {line}."),
                Check::VmCheckFailed(None) => "Rejected. Splash VM validation failed.".into(),
                Check::OtherFailure => "Check failed for another reason.".into(),
                Check::Unknown => "No validator result.".into(),
            };
            lines.push(format!("Check {} — {status}", omitted + index + 1));
        }
        if self.earlier_failures.is_empty() && self.recent.iter().all(|result| matches!(result, Check::Passed)) {
            lines.push("No rejection was recorded.".into());
        }
        lines.join("\n")
    }
}

fn parse_main_splash_line(reason: &str) -> Option<u32> {
    let rest = reason.strip_prefix("main.splash:")?;
    let digits = rest.split(':').next()?;
    digits.parse::<u32>().ok()
}

fn parse_vm_error_line(reason: &str) -> Option<u32> {
    let after = reason.strip_prefix("main.splash VM check failed: ")?;
    parse_main_splash_line(after)
}

impl ChatModel {
    pub(in crate::system_chat) fn preview_check_result(&mut self, turn: &str, fields: &Value) {
        if self.active_preview() != Some(turn) {
            return;
        }
        let Some(ok) = fields["ok"].as_bool() else { return }; // acknowledgement
        let Some(preview) = self.previews.get_mut(turn) else { return };
        // Retain only known diagnostics. Host errors can include paths or
        // arbitrary source text, and some happen before validation starts.
        let result = if ok && fields["data"]["app_id"] == preview.app_id
            && fields["data"]["admission"] == "local_developer"
        {
            Check::Passed
        } else if !ok && fields["error"]["kind"] == "studio_app_failed" {
            let reason = fields["error"]["message"].as_str().unwrap_or_default();
            if reason.starts_with("main.splash: Label has no direct wrap property.") {
                Check::LabelWrap
            } else if let Some(line) = reason.lines().next()
                .and_then(|s| s.strip_prefix("main.splash: unexpected closing '}' on line "))
                .and_then(|s| s.parse::<u32>().ok())
            {
                Check::ClosingBrace(line)
            } else if reason.contains("has flow: but closes '}' on the same line") {
                match parse_main_splash_line(reason) {
                    Some(line) => Check::PrematureContainerClose(line),
                    None => Check::OtherFailure,
                }
            } else if reason.starts_with("main.splash: pixel: fn(") {
                Check::ShaderError
            } else if reason.contains("would stop the handler because") && reason.contains("has no on_render") {
                Check::RenderTarget
            } else if reason.contains("Refresh the label at the end of") {
                Check::DeferredRestore
            } else if reason.contains("is a reserved Splash keyword") {
                Check::ReservedName
            } else if reason.contains("is not a supported Splash widget.") {
                Check::UnsupportedWidget
            } else if reason.contains("references an undeclared widget ID") {
                Check::MissingUiTarget
            } else if reason.starts_with("main.splash VM check failed:") {
                Check::VmCheckFailed(parse_vm_error_line(reason))
            } else {
                Check::OtherFailure
            }
        } else {
            Check::Unknown
        };
        preview.checks.record(result);
        self.changed();
    }

    /// Project a display snapshot only. Keep all original segments in the
    /// driver so late frames and history refreshes still reconcile normally.
    /// The returned map links summary action rows to expandable AI notes.
    pub(in crate::system_chat) fn present_studio_checks(&mut self, expanded: Option<&str>) -> HashMap<usize, String> {
        let mut toggles = HashMap::new();
        if self.previews.is_empty() && self.historical_previews.is_empty() {
            return toggles;
        }
        let mut last = HashMap::new();
        for (i, item) in self.items.iter().enumerate() {
            let (Item::Message { turn: Some(t), .. } | Item::Tool { turn: Some(t), .. }) = item else { continue };
            let finished = self.previews.get(t).is_some_and(|p| !p.live.load(Ordering::Acquire));
            if (finished || self.historical_previews.contains(t)) && !self.turn_failed(t) && self.phase.running_turn() != Some(t) {
                let entry = last.entry(t.clone()).or_insert((i, false));
                entry.0 = i;
                entry.1 |= matches!(item, Item::Message { role: Role::Assistant, .. });
            }
        }
        if last.is_empty() {
            return toggles;
        }
        for (i, mut item) in std::mem::take(&mut self.items).into_iter().enumerate() {
            let (Item::Message { turn: Some(t), .. } | Item::Tool { turn: Some(t), .. }) = &item else {
                self.items.push(item);
                continue;
            };
            let Some((turn, &(end, notes))) = last.get_key_value(t) else {
                self.items.push(item);
                continue;
            };
            if let Item::Message { role: Role::Assistant, speaker, .. } = &mut item {
                if expanded == Some(turn.as_str()) {
                    *speaker = Some("AI notes (unverified)".into());
                    self.items.push(item);
                }
            } else {
                self.items.push(item);
            }
            if i == end {
                let text = if let Some(preview) = self.previews.get(turn) {
                    let mut text = preview.checks.summary();
                    if preview.instance.is_some() {
                        text.push_str("\nPreview opened.");
                    }
                    text
                } else {
                    "Check results are unavailable for this earlier build.".into()
                };
                if notes {
                    toggles.insert(self.items.len(), turn.clone());
                }
                self.items.push(Item::Message {
                    role: Role::Assistant, text, turn: Some(turn.clone()), speaker: Some("Studio checks".into()),
                    segment: None, seq: None,
                });
            }
        }
        toggles
    }
}
