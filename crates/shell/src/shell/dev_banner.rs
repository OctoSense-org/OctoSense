//! The developer-mode banner (ADR 0004 §13): while developer mode is on, a
//! strip along the bottom of the screen says so ("Developer mode: all apps
//! have full access"), how long it lasts, and offers a one-tap **Turn off**.
//! It is drawn over everything else in the shell chrome and cannot be
//! dismissed while the mode is on. The state is `dev_mode.rs`'s, read at
//! every draw; the shell turns the mode off when [`ShellDevBanner::off_hit`]
//! says the press landed on the button.

use makepad_widgets::*;

use super::ui::{contains, rect, DrawShellFill, HAlign, ShellDraw};
use super::{alpha, rgb, ShellTokens};
use crate::dev_mode;
use crate::voice_input::{self, VoiceSnapshot, VoiceTarget};

pub const HEIGHT: f64 = 30.0;
pub const OFF_LABEL: &str = "Turn off";

/// What a tap on the developer-mode banner or its floating Voice Refine pill hit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BannerHit {
    None,
    Strip,
    TurnOff,
    ReturnToStudio,
    VoiceStart { app_id: String, title: String },
    VoiceStop,
    VoiceCancel,
    OpenAssistant,
}

script_mod! {
    use mod.prelude.widgets_internal.*
    use mod.widgets.*

    mod.widgets.ShellDevBannerBase = #(ShellDevBanner::register_widget(vm))
    mod.widgets.ShellDevBanner = set_type_default() do mod.widgets.ShellDevBannerBase {
        width: Fill
        height: Fill
        draw_bg +: {}
        d +: {}
    }
}

#[derive(Script, ScriptHook, Widget)]
pub struct ShellDevBanner {
    #[uid]
    uid: WidgetUid,
    #[source]
    source: ScriptObjectRef,
    #[walk]
    walk: Walk,
    #[layout]
    layout: Layout,
    #[redraw]
    #[live]
    draw_bg: DrawShellFill,
    #[live]
    d: ShellDraw,
    #[live]
    tokens: ShellTokens,
    #[rust]
    area: Area,
    /// Where the strip and its button were last drawn (none while off).
    #[rust]
    strip: Option<Rect>,
    #[rust]
    off: Option<Rect>,
    /// Floating Studio return & Voice Refine pill hit targets drawn over open Studio apps.
    #[rust]
    studio_return_pill: Option<Rect>,
    #[rust]
    voice_pill: Option<Rect>,
    #[rust]
    voice_hits: Vec<(Rect, BannerHit)>,
    /// The line last drawn, for the control surface and tests.
    #[rust]
    pub shown: Option<String>,
}

impl ShellDevBanner {
    /// Whether a press at `p` is on the banner's Turn off button.
    pub fn off_hit(&self, p: Vec2d) -> bool {
        self.off.is_some_and(|r| contains(r, p))
    }
    /// Whether a press at `p` is anywhere on the banner or its Studio overlay pills.
    pub fn claims(&self, p: Vec2d) -> bool {
        self.strip.is_some_and(|r| contains(r, p))
            || self.studio_return_pill.is_some_and(|r| contains(r, p))
            || self.voice_pill.is_some_and(|r| contains(r, p))
    }
    /// Resolve which banner or Voice Refine control sits at `p`.
    pub fn hit_at(&self, p: Vec2d) -> BannerHit {
        if self.off_hit(p) {
            return BannerHit::TurnOff;
        }
        for (r, hit) in &self.voice_hits {
            if contains(*r, p) {
                return hit.clone();
            }
        }
        if self.studio_return_pill.is_some_and(|r| contains(r, p)) {
            return BannerHit::ReturnToStudio;
        }
        if self.voice_pill.is_some_and(|r| contains(r, p)) {
            return BannerHit::Strip;
        }
        if self.strip.is_some_and(|r| contains(r, p)) {
            return BannerHit::Strip;
        }
        BannerHit::None
    }

    fn draw_banner(&mut self, cx: &mut Cx2d, screen: Rect) {
        self.strip = None;
        self.off = None;
        self.studio_return_pill = None;
        self.voice_pill = None;
        self.voice_hits.clear();
        let tok = self.d.tokens(self.tokens);
        let bottom_inset = cx
            .display_context
            .safe_area_insets
            .bottom
            .max(if screen.size.y > 700.0 && screen.size.x < 600.0 { 18.0 } else { 0.0 });
        let strip = if let Some((active, profile)) = dev_mode::status() {
            let line = dev_mode::banner_text(&active);
            let lasts = dev_mode::lasts_text(&active, profile, dev_mode::now());
            let strip_h = HEIGHT + bottom_inset;
            let strip = rect(screen.pos.x, screen.pos.y + screen.size.y - strip_h, screen.size.x, strip_h);
            let content_strip = rect(strip.pos.x, strip.pos.y, strip.size.x, HEIGHT);
            // A warning colour no theme uses for chrome, so it never blends in.
            let ground = rgb(0xE0, 0x8A, 0x00);
            let ink = rgb(0x1A, 0x12, 0x00);
            self.d.solid(cx, strip, ground);
            let px = tok.font.body;
            let off_w = self.d.measure(cx, true, px, OFF_LABEL) + 24.0;
            let off = rect(
                content_strip.pos.x + content_strip.size.x - off_w - 8.0,
                content_strip.pos.y + 4.0,
                off_w,
                HEIGHT - 8.0,
            );
            self.d.solid(cx, off, ink);
            self.d.label(cx, off, true, px, ground, HAlign::Center, OFF_LABEL);
            let text = rect(
                content_strip.pos.x + 12.0,
                content_strip.pos.y,
                (off.pos.x - content_strip.pos.x - 24.0).max(0.0),
                HEIGHT,
            );
            let full = format!("{line} · {lasts}");
            self.d.label_elided(cx, text, true, px, ink, HAlign::Left, &full);
            self.strip = Some(strip);
            self.off = Some(off);
            self.shown = Some(full);
            strip
        } else {
            self.shown = None;
            let safe_b = bottom_inset.max(18.0);
            rect(
                screen.pos.x,
                screen.pos.y + screen.size.y - safe_b - 6.0,
                screen.size.x,
                safe_b + 6.0,
            )
        };

        self.draw_studio_voice_pill(cx, screen, strip, &tok);
    }

    fn draw_studio_voice_pill(&mut self, cx: &mut Cx2d, screen: Rect, strip: Rect, tok: &ShellTokens) {
        if crate::system_chat::is_open() {
            return;
        }
        let Some((app_id, title)) = voice_input::active_studio() else {
            return;
        };
        let voice_ok = voice_input::supported();
        let snap = if voice_ok {
            voice_input::snapshot()
        } else {
            VoiceSnapshot::Idle
        };
        let is_studio_voice = match &snap {
            VoiceSnapshot::Preparing { target }
            | VoiceSnapshot::Recording { target, .. }
            | VoiceSnapshot::Transcribing { target }
            | VoiceSnapshot::Feedback { target, .. } => {
                matches!(target, VoiceTarget::StudioRefine { .. })
            }
            VoiceSnapshot::Idle => false,
        };
        let active_activity = crate::system_chat::active_turn_activity();

        let dark_bg = alpha(rgb(0x16, 0x20, 0x33), 0.95);
        let rim = alpha(rgb(0x94, 0xA3, 0xB8), 0.48);
        let white = rgb(0xF8, 0xFA, 0xFC);
        let sky = rgb(0x0E, 0xA5, 0xE9);
        let sky_soft = rgb(0x38, 0xBD, 0xF8);
        let red = rgb(0xEF, 0x44, 0x44);
        let px = tok.font.body;
        let small = tok.font.body_small;
        let is_zh = title.chars().any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c));
        let back_label = "\u{2039} Studio";
        let cancel_label = if is_zh { "取消" } else { "Cancel" };
        let refine_label = if is_zh { "优化" } else { "Refine" };
        let view_label = if is_zh { "查看" } else { "View" };
        let dismiss_label = if is_zh { "关闭" } else { "Dismiss" };
        let start_mic_label = if is_zh { "正在启动麦克风\u{2026}" } else { "Starting mic\u{2026}" };
        let transcribing_label = if is_zh { "正在识别语音\u{2026}" } else { "Transcribing voice\u{2026}" };

        if is_studio_voice {
            let h = 44.0;
            let margin = 12.0;
            let pill = rect(
                screen.pos.x + margin,
                strip.pos.y - h - 10.0,
                (screen.size.x - margin * 2.0).max(160.0),
                h,
            );
            self.d.rounded(cx, rect(pill.pos.x - 1.0, pill.pos.y - 1.0, pill.size.x + 2.0, pill.size.y + 2.0), 23.0, rim);
            self.d.rounded(cx, pill, 22.0, dark_bg);
            self.voice_pill = Some(pill);

            match snap {
                VoiceSnapshot::Preparing { .. } => {
                    let cancel_w = self.d.measure(cx, true, small, cancel_label) + 22.0;
                    let cancel = rect(pill.pos.x + 7.0, pill.pos.y + 7.0, cancel_w, h - 14.0);
                    self.d.rounded(cx, cancel, 15.0, alpha(white, 0.14));
                    self.d.label(cx, cancel, true, small, white, HAlign::Center, cancel_label);
                    self.voice_hits.push((cancel, BannerHit::VoiceCancel));
                    let tx = cancel.pos.x + cancel.size.x + 12.0;
                    self.d.label_elided(
                        cx,
                        rect(tx, pill.pos.y, (pill.pos.x + pill.size.x - tx - 12.0).max(0.0), h),
                        false,
                        px,
                        alpha(white, 0.85),
                        HAlign::Left,
                        start_mic_label,
                    );
                }
                VoiceSnapshot::Recording { elapsed_ms, level, .. } => {
                    let cancel_w = self.d.measure(cx, true, small, cancel_label) + 22.0;
                    let cancel = rect(pill.pos.x + 7.0, pill.pos.y + 7.0, cancel_w, h - 14.0);
                    self.d.rounded(cx, cancel, 15.0, alpha(white, 0.14));
                    self.d.label(cx, cancel, true, small, white, HAlign::Center, cancel_label);
                    self.voice_hits.push((cancel, BannerHit::VoiceCancel));

                    let refine_w = self.d.measure(cx, true, small, refine_label) + 26.0;
                    let refine = rect(
                        pill.pos.x + pill.size.x - refine_w - 7.0,
                        pill.pos.y + 6.0,
                        refine_w,
                        h - 12.0,
                    );
                    self.d.rounded(cx, refine, 16.0, sky);
                    self.d.label(cx, refine, true, small, white, HAlign::Center, refine_label);
                    self.voice_hits.push((refine, BannerHit::VoiceStop));

                    let mut mx = cancel.pos.x + cancel.size.x + 12.0;
                    let pulse = ((elapsed_ms / 500) % 2) == 0;
                    let dot = if pulse { red } else { alpha(red, 0.45) };
                    self.d.rounded(cx, rect(mx, pill.pos.y + (h - 9.0) * 0.5, 9.0, 9.0), 4.5, dot);
                    mx += 15.0;
                    let secs = elapsed_ms / 1000;
                    let timer = format!("{}:{:02}", secs / 60, secs % 60);
                    let tw = self.d.measure(cx, true, small, &timer).max(34.0);
                    self.d.label(cx, rect(mx, pill.pos.y, tw + 4.0, h), true, small, white, HAlign::Left, &timer);
                    mx += tw + 10.0;
                    let max_x = refine.pos.x - 10.0;
                    let weights = [0.4f32, 0.78, 1.0, 0.85, 0.62, 0.45];
                    for (i, w_scale) in weights.iter().enumerate() {
                        if mx + 4.0 > max_x {
                            break;
                        }
                        let wobble = (elapsed_ms as f32 * 0.012 + i as f32 * 1.3).sin() * 0.25 + 0.75;
                        let bh = (5.0 + (level * *w_scale * wobble) * 20.0).clamp(5.0, 24.0) as f64;
                        self.d.rounded(cx, rect(mx, pill.pos.y + (h - bh) * 0.5, 3.5, bh), 1.75, sky_soft);
                        mx += 7.0;
                    }
                }
                VoiceSnapshot::Transcribing { .. } => {
                    let cancel_w = self.d.measure(cx, true, small, cancel_label) + 22.0;
                    let cancel = rect(pill.pos.x + 7.0, pill.pos.y + 7.0, cancel_w, h - 14.0);
                    self.d.rounded(cx, cancel, 15.0, alpha(white, 0.14));
                    self.d.label(cx, cancel, true, small, white, HAlign::Center, cancel_label);
                    self.voice_hits.push((cancel, BannerHit::VoiceCancel));
                    let tx = cancel.pos.x + cancel.size.x + 12.0;
                    self.d.label_elided(
                        cx,
                        rect(tx, pill.pos.y, (pill.pos.x + pill.size.x - tx - 12.0).max(0.0), h),
                        true,
                        px,
                        sky_soft,
                        HAlign::Left,
                        transcribing_label,
                    );
                }
                VoiceSnapshot::Feedback { text, is_error, .. } => {
                    let back_w = self.d.measure(cx, true, small, back_label) + 22.0;
                    let back_r = rect(pill.pos.x + 7.0, pill.pos.y + 7.0, back_w, h - 14.0);
                    self.d.rounded(cx, back_r, 15.0, alpha(white, 0.14));
                    self.d.label(cx, back_r, true, small, white, HAlign::Center, back_label);
                    self.voice_hits.push((back_r, BannerHit::ReturnToStudio));

                    let open_view = !is_error || active_activity.is_some();
                    let btn_label = if open_view { view_label } else { dismiss_label };
                    let view_w = self.d.measure(cx, true, small, btn_label) + 24.0;
                    let view_r = rect(
                        pill.pos.x + pill.size.x - view_w - 7.0,
                        pill.pos.y + 7.0,
                        view_w,
                        h - 14.0,
                    );
                    self.d.rounded(cx, view_r, 15.0, if is_error && !open_view { alpha(white, 0.16) } else { sky });
                    self.d.label(
                        cx,
                        view_r,
                        true,
                        small,
                        white,
                        HAlign::Center,
                        btn_label,
                    );
                    self.voice_hits.push((
                        if open_view { pill } else { view_r },
                        if open_view { BannerHit::OpenAssistant } else { BannerHit::VoiceCancel },
                    ));
                    let color = if is_error { rgb(0xFC, 0xA5, 0xA5) } else { white };
                    let tx = back_r.pos.x + back_r.size.x + 10.0;
                    self.d.label_elided(
                        cx,
                        rect(tx, pill.pos.y, (view_r.pos.x - tx - 10.0).max(0.0), h),
                        false,
                        small,
                        color,
                        HAlign::Left,
                        &text,
                    );
                }
                VoiceSnapshot::Idle => {}
            }
            return;
        }

        // Live refinement status bar (full width with ‹ Studio + View CTA) while the
        // agent is queued, connecting, or running; dual floating pills when idle.
        if let Some(activity) = active_activity {
            let h = 44.0;
            let margin = 12.0;
            let pill = rect(
                screen.pos.x + margin,
                strip.pos.y - h - 10.0,
                (screen.size.x - margin * 2.0).max(160.0),
                h,
            );
            self.d.rounded(cx, rect(pill.pos.x - 1.0, pill.pos.y - 1.0, pill.size.x + 2.0, pill.size.y + 2.0), 23.0, rim);
            self.d.rounded(cx, pill, 22.0, dark_bg);

            let back_w = self.d.measure(cx, true, small, back_label) + 22.0;
            let back_r = rect(pill.pos.x + 6.0, pill.pos.y + 6.0, back_w, h - 12.0);
            self.d.rounded(cx, back_r, 16.0, alpha(white, 0.14));
            self.d.label(cx, back_r, true, small, white, HAlign::Center, back_label);

            let view_w = self.d.measure(cx, true, small, view_label) + 24.0;
            let view_r = rect(
                pill.pos.x + pill.size.x - view_w - 6.0,
                pill.pos.y + 6.0,
                view_w,
                h - 12.0,
            );
            self.d.rounded(cx, view_r, 16.0, sky);
            self.d.label(cx, view_r, true, small, white, HAlign::Center, view_label);

            let dot_x = back_r.pos.x + back_r.size.x + 10.0;
            self.d.rounded(cx, rect(dot_x, pill.pos.y + (h - 9.0) * 0.5, 9.0, 9.0), 4.5, sky_soft);
            let label = if is_zh {
                format!("正在优化 {title} \u{00b7} {activity}")
            } else {
                format!("Refining {title} \u{00b7} {activity}")
            };
            let tx = dot_x + 15.0;
            self.d.label_elided(
                cx,
                rect(tx, pill.pos.y, (view_r.pos.x - tx - 10.0).max(0.0), h),
                true,
                small,
                white,
                HAlign::Left,
                &label,
            );
            self.voice_pill = Some(pill);
            self.voice_hits.push((back_r, BannerHit::ReturnToStudio));
            self.voice_hits.push((pill, BannerHit::OpenAssistant));
        } else {
            let h = 40.0;
            let back_w = self.d.measure(cx, true, small, back_label) + 28.0;
            let back_pill = rect(
                screen.pos.x + 12.0,
                strip.pos.y - h - 10.0,
                back_w,
                h,
            );
            self.d.rounded(cx, rect(back_pill.pos.x - 1.0, back_pill.pos.y - 1.0, back_pill.size.x + 2.0, back_pill.size.y + 2.0), 21.0, rim);
            self.d.rounded(cx, back_pill, 20.0, dark_bg);
            self.d.label(cx, back_pill, true, small, white, HAlign::Center, back_label);
            self.studio_return_pill = Some(back_pill);
            self.voice_hits.push((back_pill, BannerHit::ReturnToStudio));

            if voice_ok {
                let label = if is_zh { "语音微调" } else { "Voice Refine" };
                let w = self.d.measure(cx, true, small, label) + 40.0;
                let pill = rect(
                    screen.pos.x + screen.size.x - w - 12.0,
                    strip.pos.y - h - 10.0,
                    w,
                    h,
                );
                self.d.rounded(cx, rect(pill.pos.x - 1.0, pill.pos.y - 1.0, pill.size.x + 2.0, pill.size.y + 2.0), 21.0, rim);
                self.d.rounded(cx, pill, 20.0, dark_bg);
                self.d.rounded(cx, rect(pill.pos.x + 13.0, pill.pos.y + (h - 9.0) * 0.5, 9.0, 9.0), 4.5, sky_soft);
                self.d.label(
                    cx,
                    rect(pill.pos.x + 26.0, pill.pos.y, w - 34.0, h),
                    true,
                    small,
                    white,
                    HAlign::Left,
                    label,
                );
                self.voice_pill = Some(pill);
                self.voice_hits.push((pill, BannerHit::VoiceStart { app_id, title }));
            }
        }
    }
}

impl Widget for ShellDevBanner {
    fn draw_walk(&mut self, cx: &mut Cx2d, _scope: &mut Scope, walk: Walk) -> DrawStep {
        cx.begin_turtle(walk, self.layout);
        let screen = cx.turtle().rect();
        self.d.begin_surface(cx);
        self.draw_banner(cx, screen);
        self.d.end_surface(cx);
        cx.end_turtle_with_area(&mut self.area);
        DrawStep::done()
    }

    // The shell routes presses (lib.rs `dev_banner_pointer`); nothing here.
    fn handle_event(&mut self, _cx: &mut Cx, _event: &Event, _scope: &mut Scope) {}
}
