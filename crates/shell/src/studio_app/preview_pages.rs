//! Rich multi-page real-app views, realistic fake datasets, drill-down detail pages,
//! and full-screen interactive preview chrome for all 8 Studio templates across
//! all 25 Judge-certified artistic UX styles.

use super::*;

#[derive(Clone, Copy)]
pub(super) struct PreviewTheme {
    pub canvas: Vec4f,
    pub surface: Vec4f,
    pub ink: Vec4f,
    pub muted: Vec4f,
    pub accent_a: Vec4f,
    pub accent_b: Vec4f,
    pub border: Vec4f,
    pub is_dark: bool,
    pub radius: f32,
    pub hard_shadow: bool,
}

impl PreviewTheme {
    pub fn for_archetype(archetype: &str, variant: Option<&templates::StyleVariant>) -> Self {
        if let Some(v) = variant {
            let radius = match v.id {
                "bauhaus" | "weimar_bauhaus" | "swiss_brutal" | "nouvelle_vague" | "ft_broadsheet"
                | "crt_amber" | "bloomberg" | "pixel_diorama" => 0.0,
                "neobrutalist" | "vogue" | "swiss_museum" => 2.0,
                "solari" | "cyanotype" | "aviation_radar" | "art_deco" => 5.0,
                "braun" | "clinical" | "risograph" | "ukiyoe" => 8.0,
                _ => 14.0,
            };
            let hard_shadow = matches!(v.id, "neobrutalist" | "pixel_diorama");
            return Self {
                canvas: rgb(v.canvas.0, v.canvas.1, v.canvas.2),
                surface: rgb(v.surface.0, v.surface.1, v.surface.2),
                ink: rgb(v.ink.0, v.ink.1, v.ink.2),
                muted: rgb(v.muted.0, v.muted.1, v.muted.2),
                accent_a: rgb(v.accent_a.0, v.accent_a.1, v.accent_a.2),
                accent_b: rgb(v.accent_b.0, v.accent_b.1, v.accent_b.2),
                border: rgb(v.border.0, v.border.1, v.border.2),
                is_dark: v.is_dark,
                radius,
                hard_shadow,
            };
        }
        match archetype {
            "pocket_ledger" => Self {
                canvas: rgb(0x0B, 0x11, 0x20),
                surface: rgb(0x11, 0x18, 0x27),
                ink: rgb(0xF8, 0xFA, 0xFC),
                muted: rgb(0x94, 0xA3, 0xB8),
                accent_a: rgb(0x10, 0xB9, 0x81),
                accent_b: rgb(0x38, 0xBD, 0xF8),
                border: rgb(0x1F, 0x29, 0x37),
                is_dark: true,
                radius: 14.0,
                hard_shadow: false,
            },
            "focus_timer" => Self {
                canvas: rgb(0xF4, 0xF2, 0xEE),
                surface: rgb(0xFF, 0xFF, 0xFF),
                ink: rgb(0x18, 0x18, 0x1B),
                muted: rgb(0x71, 0x71, 0x7A),
                accent_a: rgb(0xEA, 0x58, 0x0C),
                accent_b: rgb(0x27, 0x27, 0x2A),
                border: rgb(0xD6, 0xD3, 0xCD),
                is_dark: false,
                radius: 12.0,
                hard_shadow: false,
            },
            "habit_grid" => Self {
                canvas: rgb(0xF0, 0xFD, 0xF4),
                surface: rgb(0xFF, 0xFF, 0xFF),
                ink: rgb(0x0F, 0x17, 0x2A),
                muted: rgb(0x64, 0x74, 0x8B),
                accent_a: rgb(0x05, 0x96, 0x69),
                accent_b: rgb(0x10, 0xB9, 0x81),
                border: rgb(0xA7, 0xF3, 0xD0),
                is_dark: false,
                radius: 14.0,
                hard_shadow: false,
            },
            _ => Self {
                canvas: rgb(0xFF, 0xFF, 0xFF),
                surface: rgb(0xF8, 0xFA, 0xFC),
                ink: rgb(0x0F, 0x17, 0x2A),
                muted: rgb(0x64, 0x74, 0x8B),
                accent_a: rgb(0x02, 0x84, 0xC7),
                accent_b: rgb(0x63, 0x66, 0xF1),
                border: rgb(0xE2, 0xE8, 0xF0),
                is_dark: false,
                radius: 14.0,
                hard_shadow: false,
            },
        }
    }

    #[inline]
    pub fn on_accent(&self) -> Vec4f {
        // High-contrast ink over accent_a (handles bright yellow/lime/white accents cleanly).
        let lum = 0.299 * self.accent_a.x + 0.587 * self.accent_a.y + 0.114 * self.accent_a.z;
        if lum > 0.62 {
            rgb(0x0B, 0x0B, 0x0E)
        } else {
            rgb(0xFF, 0xFF, 0xFF)
        }
    }

    #[inline]
    pub fn card_fill(&self) -> Vec4f {
        // Guard against styles where `surface` is a bold accent block (Bauhaus blue, New Wave black).
        let lum_s = 0.299 * self.surface.x + 0.587 * self.surface.y + 0.114 * self.surface.z;
        let lum_i = 0.299 * self.ink.x + 0.587 * self.ink.y + 0.114 * self.ink.z;
        if (lum_s - lum_i).abs() < 0.26 {
            if self.is_dark {
                rgb(0x1B, 0x20, 0x28)
            } else {
                rgb(0xFF, 0xFF, 0xFF)
            }
        } else {
            self.surface
        }
    }
}

pub(super) fn preview_tabs_for(archetype: &str) -> [&'static str; 4] {
    preview_tabs_for_locale(archetype, false)
}

pub(super) fn preview_tabs_for_locale(archetype: &str, zh: bool) -> [&'static str; 4] {
    if zh {
        return match archetype {
            "wanderatlas" => ["行程", "日程", "打包", "钱包"],
            "skypulse" => ["实时", "七日", "空气", "城市"],
            "parislumiere" => ["探索", "漫步", "法语", "收藏"],
            "pulsewire" => ["快讯", "早报", "赛道", "收藏"],
            "habit_grid" => ["热力图", "习惯", "连续", "日记"],
            "pocket_ledger" => ["总览", "流水", "预算", "洞察"],
            "focus_timer" => ["计时", "任务", "统计", "白噪音"],
            _ => ["今日", "呼吸", "习惯", "洞察"],
        };
    }
    match archetype {
        "wanderatlas" => ["Trip", "Itinerary", "Packing", "Wallet"],
        "skypulse" => ["Now", "7-Day", "Air & UV", "Cities"],
        "parislumiere" => ["Explore", "Walks", "Phrases", "Saved"],
        "pulsewire" => ["Wire", "Briefing", "Topics", "Saved"],
        "habit_grid" => ["Heatmap", "Habits", "Streaks", "Journal"],
        "pocket_ledger" => ["Overview", "Activity", "Budgets", "Insights"],
        "focus_timer" => ["Chrono", "Tasks", "Stats", "Ambient"],
        _ => ["Today", "Breathe", "Rituals", "Insights"],
    }
}

impl StudioAppView {
    #[inline]
    fn is_checked(&self, bit: u32) -> bool {
        (self.preview_checked & (1u32 << (bit & 31))) != 0
    }

    fn draw_themed_card(&mut self, cx: &mut Cx2d, r: Rect, th: &PreviewTheme, selected: bool) {
        if th.hard_shadow {
            self.d.solid(
                cx,
                rect(r.pos.x + 3.5, r.pos.y + 3.5, r.size.x, r.size.y),
                rgb(0x0B, 0x0B, 0x0D),
            );
        }
        let fill = th.card_fill();
        let bd = if selected { th.accent_a } else { th.border };
        self.draw_card_box(cx, r, th.radius, fill, bd, selected);
    }

    fn draw_themed_pill(
        &mut self,
        cx: &mut Cx2d,
        r: Rect,
        th: &PreviewTheme,
        active: bool,
        label: &str,
        font_px: f64,
    ) {
        if active {
            self.d.rounded(cx, r, (th.radius * 0.7).min(14.0) as f64, th.accent_a);
            self.d.label_elided(
                cx,
                rect(r.pos.x + 5.0, r.pos.y, (r.size.x - 10.0).max(16.0), r.size.y),
                true,
                font_px,
                th.on_accent(),
                HAlign::Center,
                label,
            );
        } else {
            self.draw_card_box(cx, r, (th.radius * 0.7).min(14.0), th.card_fill(), th.border, false);
            self.d.label_elided(
                cx,
                rect(r.pos.x + 5.0, r.pos.y, (r.size.x - 10.0).max(16.0), r.size.y),
                false,
                font_px,
                th.ink,
                HAlign::Center,
                label,
            );
        }
    }

    fn draw_app_tab_bar(
        &mut self,
        cx: &mut Cx2d,
        bar_r: Rect,
        archetype: &str,
        th: &PreviewTheme,
        compact: bool,
        zh: bool,
    ) {
        let tabs = preview_tabs_for_locale(archetype, zh);
        let fill = th.card_fill();
        let rad = if compact {
            th.radius.min(14.0)
        } else {
            th.radius.min(24.0)
        };
        if th.hard_shadow {
            self.d.solid(
                cx,
                rect(bar_r.pos.x + 3.0, bar_r.pos.y + 3.0, bar_r.size.x, bar_r.size.y),
                rgb(0x0B, 0x0B, 0x0D),
            );
        }
        self.draw_card_box(cx, bar_r, rad, fill, th.border, false);

        let pad = if compact { 4.0 } else { 6.0 };
        let tw = (bar_r.size.x - pad * 2.0) / 4.0;
        let active_idx = self.preview_tab.min(3);
        let font_px = if compact { 10.5 } else { 12.0 };
        for (i, lbl) in tabs.iter().enumerate() {
            let tr = rect(
                bar_r.pos.x + pad + (i as f64) * tw,
                bar_r.pos.y + pad,
                tw,
                bar_r.size.y - pad * 2.0,
            );
            let on = i == active_idx && self.preview_detail.is_none();
            if on {
                self.d.rounded(cx, tr, (rad * 0.75).max(2.0) as f64, th.accent_a);
                self.d.label_elided(
                    cx,
                    rect(tr.pos.x + 3.0, tr.pos.y, (tr.size.x - 6.0).max(16.0), tr.size.y),
                    true,
                    font_px,
                    th.on_accent(),
                    HAlign::Center,
                    lbl,
                );
            } else {
                self.d.label_elided(
                    cx,
                    rect(tr.pos.x + 3.0, tr.pos.y, (tr.size.x - 6.0).max(16.0), tr.size.y),
                    false,
                    font_px,
                    th.muted,
                    HAlign::Center,
                    lbl,
                );
            }
            self.push_hit(tr, HitAction::SetPreviewTab(i));
        }
    }

    /// Edge-to-edge Full-Screen Interactive Multi-Page App Preview with persistent
    /// `< Templates` return pill, live 5-style switcher, and native 4-tab navigation.
    pub(super) fn draw_fullscreen_preview_screen(
        &mut self,
        cx: &mut Cx2d,
        project: &StudioProject,
        screen: Rect,
        safe_top: f64,
        safe_bottom: f64,
        t: f32,
    ) {
        let archetype = self.preview_archetype(project);
        let active_variant =
            templates::find_style_variant(archetype, project.style_variant.as_deref());
        let th = PreviewTheme::for_archetype(archetype, active_variant);

        // Full edge-to-edge themed app canvas
        self.d.solid(cx, screen, th.canvas);

        let pad = 16.0;
        let content_w = (screen.size.x - pad * 2.0).min(560.0).max(280.0);
        let left = screen.pos.x + (screen.size.x - content_w) * 0.5;

        let top_bar_h = 40.0;
        let top_bar_y = screen.pos.y + safe_top;
        let tab_bar_h = 54.0;
        let tab_bar_y = screen.pos.y + screen.size.y - safe_bottom - tab_bar_h;

        // Scrollable app content area between the return bar and the bottom app tab bar
        let body_top = top_bar_y + top_bar_h + 10.0;
        let vis_scroll = self.visual_scroll();
        let start_y = body_top - vis_scroll;

        let end_y = self.draw_multipage_body(
            cx,
            project,
            archetype,
            active_variant,
            &th,
            left,
            start_y,
            content_w,
            t,
            true,
        );

        let content_h = (end_y - start_y).max(0.0);
        let visible_h = (tab_bar_y - 12.0 - body_top).max(1.0);
        self.max_scroll = (content_h - visible_h).max(0.0);
        self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll);

        // Opaque top safe-area backdrop so scrolling content stays cleanly behind the Studio return bar
        self.d.solid(
            cx,
            rect(screen.pos.x, screen.pos.y, screen.size.x, body_top - screen.pos.y - 2.0),
            th.canvas,
        );
        self.draw_fullscreen_return_bar(cx, left, top_bar_y, content_w, top_bar_h, archetype, active_variant, &th);

        // Opaque bottom backdrop + Native 4-Tab App Navigation Bar
        self.d.solid(
            cx,
            rect(
                screen.pos.x,
                tab_bar_y - 10.0,
                screen.size.x,
                screen.pos.y + screen.size.y - (tab_bar_y - 10.0),
            ),
            th.canvas,
        );
        let bar_r = rect(left, tab_bar_y, content_w, tab_bar_h);
        self.draw_app_tab_bar(cx, bar_r, archetype, &th, false, project.is_chinese());
    }

    /// Interactive Multi-Page Template Showcase (opened when browsing a template from Home):
    /// lets the user explore all 4 pages, drill into details, flip all 5 artistic UX styles,
    /// speak a custom app request ("用这个模版做一个xxx app"), or tap `Make App with Template`
    /// without cluttering `My Work` until they choose to create it.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_template_preview_screen(
        &mut self,
        cx: &mut Cx2d,
        template_id: &str,
        style_variant: Option<&str>,
        screen: Rect,
        safe_top: f64,
        safe_bottom: f64,
        t: f32,
    ) {
        let tpl = templates::find_template(template_id).unwrap_or(&templates::TEMPLATES[0]);
        let archetype = tpl.id;
        let active_variant = templates::find_style_variant(archetype, style_variant);
        let th = PreviewTheme::for_archetype(archetype, active_variant);

        // Lightweight ephemeral preview descriptor (zero disk I/O while browsing).
        let preview_proj = StudioProject {
            id: format!("preview-{archetype}"),
            app_id: format!("dev.studio.{}", archetype.replace('_', "-")),
            title: tpl.name.to_string(),
            subtitle: tpl.subtitle.to_string(),
            idea: tpl.starter_idea.to_string(),
            category: tpl.store_category.to_string(),
            template_id: Some(tpl.id.to_string()),
            style_variant: active_variant.map(|v| v.id.to_string()),
            style: tpl.default_style,
            icon: tpl.icon,
            stage: ProjectStage::Develop,
            version: 1,
            semver: "1.0.0".to_string(),
            ux_score: active_variant.map(|v| v.judge_score).unwrap_or(96),
            installed: false,
            published_to_hub: false,
            updated_at: 0,
            last_status: String::new(),
            share_path: None,
            submission_path: None,
            locale: "en".to_string(),
            recent_changes: Vec::new(),
        };

        self.d.solid(cx, screen, th.canvas);

        let pad = 16.0;
        let content_w = (screen.size.x - pad * 2.0).min(560.0).max(280.0);
        let left = screen.pos.x + (screen.size.x - content_w) * 0.5;

        let top_bar_h = 40.0;
        let top_bar_y = screen.pos.y + safe_top;
        let tab_bar_h = 50.0;
        let tab_bar_y = screen.pos.y + screen.size.y - safe_bottom - tab_bar_h;
        let cta_bar_h = 52.0;
        let cta_bar_y = tab_bar_y - cta_bar_h - 8.0;

        let body_top = top_bar_y + top_bar_h + 10.0;
        let vis_scroll = self.visual_scroll();
        let start_y = body_top - vis_scroll;

        let end_y = self.draw_multipage_body(
            cx,
            &preview_proj,
            archetype,
            active_variant,
            &th,
            left,
            start_y,
            content_w,
            t,
            true,
        );

        let content_h = (end_y - start_y).max(0.0);
        let visible_h = (cta_bar_y - 12.0 - body_top).max(1.0);
        self.max_scroll = (content_h - visible_h).max(0.0);
        self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll);

        // Opaque top bar: `< Templates` + live 5-style switcher
        self.d.solid(
            cx,
            rect(screen.pos.x, screen.pos.y, screen.size.x, body_top - screen.pos.y - 2.0),
            th.canvas,
        );
        self.draw_template_preview_top_bar(
            cx,
            left,
            top_bar_y,
            content_w,
            top_bar_h,
            tpl.name,
            archetype,
            active_variant,
            &th,
        );

        // Opaque bottom dock: Creation Bar (`Speak to Make` + `Make App with Template`) + 4-Tab Bar
        self.d.solid(
            cx,
            rect(
                screen.pos.x,
                cta_bar_y - 10.0,
                screen.size.x,
                screen.pos.y + screen.size.y - (cta_bar_y - 10.0),
            ),
            th.canvas,
        );
        self.d.solid(
            cx,
            rect(screen.pos.x, cta_bar_y - 10.0, screen.size.x, 1.0),
            th.border,
        );
        self.draw_template_creation_bar(cx, left, cta_bar_y, content_w, cta_bar_h, &th, t);
        let bar_r = rect(left, tab_bar_y, content_w, tab_bar_h);
        self.draw_app_tab_bar(cx, bar_r, archetype, &th, false, false);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_template_preview_top_bar(
        &mut self,
        cx: &mut Cx2d,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        tpl_name: &str,
        archetype: &str,
        variant: Option<&templates::StyleVariant>,
        th: &PreviewTheme,
    ) {
        let pill_bg = if th.is_dark {
            alpha(rgb(0xFF, 0xFF, 0xFF), 0.14)
        } else {
            alpha(rgb(0x0F, 0x17, 0x2A), 0.08)
        };

        // Left: `< Templates`
        let back_w = 112.0;
        let back_r = rect(x, y + 4.0, back_w, h - 8.0);
        self.draw_card_box(cx, back_r, 16.0, pill_bg, th.border, false);
        self.d.label(
            cx,
            back_r,
            true,
            12.5,
            th.ink,
            HAlign::Center,
            "\u{2039} Templates",
        );
        self.push_hit(back_r, HitAction::ExitFullScreenToTemplates);

        // Right: Live 5-style switcher pill (or template badge for utility templates)
        let right_x = back_r.pos.x + back_w + 8.0;
        let right_w = (x + w - right_x).max(80.0);
        let right_r = rect(right_x, y + 4.0, right_w, h - 8.0);
        let variants = templates::styles_for_template(archetype);
        if let Some(v) = variant {
            if !variants.is_empty() {
                let idx = variants.iter().position(|it| it.id == v.id).unwrap_or(0) + 1;
                let lbl = format!("Style: {}  {idx}/{} \u{21bb}", v.short_label, variants.len());
                self.draw_card_box(cx, right_r, 16.0, th.card_fill(), th.border, false);
                self.d.label_elided(
                    cx,
                    rect(right_r.pos.x + 10.0, right_r.pos.y, right_w - 20.0, right_r.size.y),
                    true,
                    11.5,
                    th.ink,
                    HAlign::Center,
                    &lbl,
                );
                self.push_hit(right_r, HitAction::CyclePreviewStyle);
                return;
            }
        }
        let lbl = format!("{tpl_name} \u{00b7} 4-Page Template");
        self.draw_card_box(cx, right_r, 16.0, th.card_fill(), th.border, false);
        self.d.label_elided(
            cx,
            rect(right_r.pos.x + 10.0, right_r.pos.y, right_w - 20.0, right_r.size.y),
            true,
            11.5,
            th.muted,
            HAlign::Center,
            &lbl,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_template_creation_bar(
        &mut self,
        cx: &mut Cx2d,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        th: &PreviewTheme,
        t: f32,
    ) {
        let white = rgb(0xFF, 0xFF, 0xFF);
        let gap = 8.0;
        let voice_w = ((w - gap) * 0.43).clamp(124.0, 192.0);
        let make_w = (w - gap - voice_w).max(120.0);

        let snap = voice_input::snapshot();
        let recording = matches!(
            &snap,
            VoiceSnapshot::Recording {
                target: VoiceTarget::StudioTemplateBuild { .. },
                ..
            }
        );
        let busy = matches!(
            &snap,
            VoiceSnapshot::Preparing {
                target: VoiceTarget::StudioTemplateBuild { .. }
            } | VoiceSnapshot::Transcribing {
                target: VoiceTarget::StudioTemplateBuild { .. }
            }
        );

        let vr = rect(x, y + 3.0, voice_w, h - 6.0);
        if recording {
            // Live floating prompt hint right above the creation bar so users know they can speak freely
            let hint_r = rect(x, y - 34.0, w, 26.0);
            self.d.rounded(cx, hint_r, 13.0, alpha(rgb(0x0F, 0x17, 0x2A), 0.92));
            self.d.label_elided(
                cx,
                rect(hint_r.pos.x + 12.0, hint_r.pos.y, (hint_r.size.x - 24.0).max(80.0), 26.0),
                true,
                11.0,
                rgb(0xF8, 0xFA, 0xFC),
                HAlign::Center,
                "Listening \u{00b7} Say \"Make a Tokyo food app\" / \u{201c}\u{7528}\u{8fd9}\u{4e2a}\u{6a21}\u{7248}\u{505a}\u{4e00}\u{4e2a}xxx app\u{201d}",
            );

            // Live coral-red recording pill with animated waveform + cancel X on right
            self.d.rounded(cx, vr, 18.0, rgb(0xEF, 0x44, 0x44));
            let level = match &snap {
                VoiceSnapshot::Recording { level, .. } => (*level).max(0.25),
                _ => 0.4,
            };
            let weights = [0.45f32, 0.9, 1.0, 0.65];
            for (i, ws) in weights.iter().enumerate() {
                let bh = (7.0 + level * *ws * 16.0) as f64;
                let bx = vr.pos.x + 12.0 + (i as f64) * 5.0;
                self.d.rounded(
                    cx,
                    rect(bx, vr.pos.y + (vr.size.y - bh) * 0.5, 3.0, bh),
                    1.5,
                    white,
                );
            }
            let stop_w = (vr.size.x - 32.0).max(60.0);
            self.d.label_elided(
                cx,
                rect(vr.pos.x + 34.0, vr.pos.y, stop_w - 34.0, vr.size.y),
                true,
                11.5,
                white,
                HAlign::Left,
                "Tap Done",
            );
            self.push_hit(rect(vr.pos.x, vr.pos.y, stop_w, vr.size.y), HitAction::TemplateStopVoice);

            let cancel_r = rect(vr.pos.x + vr.size.x - 30.0, vr.pos.y, 30.0, vr.size.y);
            self.d.label(cx, cancel_r, true, 13.0, alpha(white, 0.9), HAlign::Center, "\u{00d7}");
            self.push_hit(cancel_r, HitAction::TemplateCancelVoice);
        } else if busy {
            self.d.rounded(cx, vr, 18.0, rgb(0x4F, 0x46, 0xE5));
            self.d.label(cx, vr, true, 12.0, white, HAlign::Center, "Creating\u{2026}");
            self.push_hit(vr, HitAction::TemplateCancelVoice);
        } else {
            let v_bg = if th.is_dark {
                rgb(0x1E, 0x29, 0x3B)
            } else {
                rgb(0x0F, 0x17, 0x2A)
            };
            self.draw_card_box(cx, vr, 18.0, v_bg, alpha(rgb(0x38, 0xBD, 0xF8), 0.5), false);
            self.draw_icon_glyph(
                cx,
                rect(vr.pos.x + 9.0, vr.pos.y + (vr.size.y - 22.0) * 0.5, 22.0, 22.0),
                6.0,
                rgb(0x38, 0xBD, 0xF8),
                rgb(0x81, 0x8C, 0xF8),
                t,
            );
            self.d.label_elided(
                cx,
                rect(vr.pos.x + 33.0, vr.pos.y, (vr.size.x - 41.0).max(40.0), vr.size.y),
                true,
                11.5,
                white,
                HAlign::Left,
                "Voice Make",
            );
            self.push_hit(vr, HitAction::TemplateSpeak);
        }

        // Right: Primary electric gradient CTA — `Make App with Template`
        let mr = rect(x + voice_w + gap, y + 3.0, make_w, h - 6.0);
        self.draw_grad_pill(cx, mr, 18.0, rgb(0x0E, 0xA5, 0xE9), rgb(0x25, 0x63, 0xEB));
        self.d.label_elided(
            cx,
            rect(mr.pos.x + 10.0, mr.pos.y, (mr.size.x - 20.0).max(60.0), mr.size.y),
            true,
            12.5,
            white,
            HAlign::Center,
            "Make App with Template",
        );
        self.push_hit(mr, HitAction::MakeAppFromTemplate);
    }

    fn draw_fullscreen_return_bar(
        &mut self,
        cx: &mut Cx2d,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        archetype: &str,
        variant: Option<&templates::StyleVariant>,
        th: &PreviewTheme,
    ) {
        let pill_bg = if th.is_dark {
            alpha(rgb(0xFF, 0xFF, 0xFF), 0.14)
        } else {
            alpha(rgb(0x0F, 0x17, 0x2A), 0.08)
        };
        let pill_fg = th.ink;

        // Left: `< Templates` — 1-tap return directly to Studio Template Browsing!
        let back_w = 112.0;
        let back_r = rect(x, y + 4.0, back_w, h - 8.0);
        self.draw_card_box(cx, back_r, 16.0, pill_bg, th.border, false);
        self.d.label(
            cx,
            back_r,
            true,
            12.5,
            pill_fg,
            HAlign::Center,
            "\u{2039} Templates",
        );
        self.push_hit(back_r, HitAction::ExitFullScreenToTemplates);

        // Right: `Edit` — return to Step 2 workspace editor
        let edit_w = 68.0;
        let edit_r = rect(x + w - edit_w, y + 4.0, edit_w, h - 8.0);
        self.draw_card_box(cx, edit_r, 16.0, th.accent_a, th.accent_a, false);
        self.d.label(
            cx,
            edit_r,
            true,
            12.0,
            th.on_accent(),
            HAlign::Center,
            "Edit",
        );
        self.push_hit(edit_r, HitAction::ExitFullScreenToEditor);

        // Center: Live pulsing AI Building badge while AI runs in background, else active UX Style switcher!
        let variants = templates::styles_for_template(archetype);
        let mid_x = back_r.pos.x + back_w + 8.0;
        let mid_w = (edit_r.pos.x - mid_x - 8.0).max(60.0);
        let mid_r = rect(mid_x, y + 4.0, mid_w, h - 8.0);
        if crate::system_chat::is_turn_active() {
            let secs = self
                .ai_build_started
                .map(|s| s.elapsed().as_secs())
                .unwrap_or(0);
            let lbl = format!("\u{27f3} AI Building {secs}s");
            self.draw_grad_pill(cx, mid_r, 16.0, rgb(0x0E, 0xA5, 0xE9), rgb(0x63, 0x66, 0xF1));
            self.d.label_elided(
                cx,
                rect(mid_r.pos.x + 8.0, mid_r.pos.y, mid_w - 16.0, mid_r.size.y),
                true,
                11.0,
                rgb(0xFF, 0xFF, 0xFF),
                HAlign::Center,
                &lbl,
            );
            self.push_hit(mid_r, HitAction::OpenAssistant);
            self.ensure_motion_frame(cx.cx);
            return;
        }
        if let Some(v) = variant {
            if !variants.is_empty() {
                let idx = variants.iter().position(|it| it.id == v.id).unwrap_or(0) + 1;
                let lbl = format!("{}  {idx}/{} \u{21bb}", v.short_label, variants.len());
                self.draw_card_box(cx, mid_r, 16.0, th.card_fill(), th.border, false);
                self.d.label_elided(
                    cx,
                    rect(mid_r.pos.x + 8.0, mid_r.pos.y, mid_w - 16.0, mid_r.size.y),
                    true,
                    11.5,
                    th.ink,
                    HAlign::Center,
                    &lbl,
                );
                self.push_hit(mid_r, HitAction::CyclePreviewStyle);
                return;
            }
        }
        self.d.label_elided(
            cx,
            mid_r,
            true,
            12.5,
            th.muted,
            HAlign::Center,
            "Live Preview",
        );
    }

    /// Embedded multi-page interactive preview inside Step 2 (Develop):
    /// renders the active page (or drill-down detail) + a working 4-tab bar at the bottom.
    pub(super) fn draw_embedded_multipage_preview(
        &mut self,
        cx: &mut Cx2d,
        project: &StudioProject,
        archetype: &str,
        active_variant: Option<&templates::StyleVariant>,
        px: f64,
        py: f64,
        pw: f64,
        body_h: f64,
        t: f32,
    ) {
        let th = PreviewTheme::for_archetype(archetype, active_variant);
        let tab_h = 36.0;
        let _end_y = self.draw_multipage_body(
            cx,
            project,
            archetype,
            active_variant,
            &th,
            px,
            py,
            pw,
            t,
            false,
        );
        // Bottom interactive 4-tab bar pinned at the foot of the embedded preview frame
        let bar_r = rect(px, py + body_h - tab_h, pw, tab_h);
        self.draw_app_tab_bar(cx, bar_r, archetype, &th, true, project.is_chinese());
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_multipage_body(
        &mut self,
        cx: &mut Cx2d,
        project: &StudioProject,
        archetype: &str,
        active_variant: Option<&templates::StyleVariant>,
        th: &PreviewTheme,
        px: f64,
        py: f64,
        pw: f64,
        t: f32,
        fullscreen: bool,
    ) -> f64 {
        let zh = project.is_chinese();
        // If user drilled into a detail page, render that detail page cleanly with `< Back`.
        if let Some(detail_idx) = self.preview_detail {
            return self.draw_preview_detail_page(cx, archetype, th, detail_idx, px, py, pw, fullscreen, zh);
        }

        let tab = self.preview_tab.min(3);
        if tab == 0 {
            // Tab 0 preserves all 25 Judge-certified bespoke artistic layouts!
            let base_end = match archetype {
                "wanderatlas" => {
                    self.draw_preview_wanderatlas(
                        cx,
                        project,
                        active_variant.unwrap_or(&templates::TRAVEL_STYLES[0]),
                        px,
                        py,
                        pw,
                        t,
                    );
                    py + 374.0
                }
                "skypulse" => {
                    self.draw_preview_skypulse(
                        cx,
                        project,
                        active_variant.unwrap_or(&templates::WEATHER_STYLES[0]),
                        px,
                        py,
                        pw,
                        t,
                    );
                    py + 374.0
                }
                "parislumiere" => {
                    self.draw_preview_parislumiere(
                        cx,
                        project,
                        active_variant.unwrap_or(&templates::PARIS_STYLES[0]),
                        px,
                        py,
                        pw,
                        t,
                    );
                    py + 374.0
                }
                "pulsewire" => {
                    self.draw_preview_pulsewire(
                        cx,
                        project,
                        active_variant.unwrap_or(&templates::TECHNEWS_STYLES[0]),
                        px,
                        py,
                        pw,
                    );
                    py + 374.0
                }
                "habit_grid" => {
                    self.draw_preview_habit_grid(cx, project, px, py, pw);
                    py + 370.0
                }
                "pocket_ledger" => {
                    self.draw_preview_pocket_ledger(cx, project, px, py, pw, t);
                    py + 370.0
                }
                "focus_timer" => {
                    self.draw_preview_focus_timer(cx, project, px, py, pw);
                    py + 370.0
                }
                _ => {
                    self.draw_preview_auraflow(
                        cx,
                        project,
                        active_variant.unwrap_or(&templates::WELLNESS_STYLES[0]),
                        px,
                        py,
                        pw,
                        t,
                    );
                    py + 374.0
                }
            };
            if !fullscreen {
                return base_end;
            }
            // In Full-Screen mode, extend Tab 0 below the fold with rich interactive cards so
            // scrolling feels like a complete, authentic mobile app!
            return self.draw_tab0_fullscreen_extension(cx, archetype, th, px, base_end + 10.0, pw, zh);
        }

        // Tabs 1..=3: Genuine multi-page app screens with rich fake data & drill-down links!
        match archetype {
            "wanderatlas" => self.draw_wanderatlas_page(cx, th, tab, px, py, pw, fullscreen),
            "skypulse" => self.draw_skypulse_page(cx, th, tab, px, py, pw, fullscreen),
            "parislumiere" => self.draw_parislumiere_page(cx, th, tab, px, py, pw, fullscreen),
            "pulsewire" => self.draw_pulsewire_page(cx, th, tab, px, py, pw, fullscreen),
            "habit_grid" => self.draw_habit_page(cx, th, tab, px, py, pw, fullscreen),
            "pocket_ledger" => self.draw_ledger_page(cx, th, tab, px, py, pw, fullscreen, zh),
            "focus_timer" => self.draw_focus_page(cx, th, tab, px, py, pw, fullscreen),
            _ => self.draw_auraflow_page(cx, th, tab, px, py, pw, fullscreen),
        }
    }

    // ------------------------------------------------------------------
    // Full-Screen Below-the-Fold Extensions for Tab 0 (Real-App Depth)
    // ------------------------------------------------------------------
    #[allow(clippy::too_many_arguments)]
    fn draw_tab0_fullscreen_extension(
        &mut self,
        cx: &mut Cx2d,
        archetype: &str,
        th: &PreviewTheme,
        px: f64,
        mut py: f64,
        pw: f64,
        zh: bool,
    ) -> f64 {
        let (sec_title, cards): (&str, [(&str, &str, &str, usize); 3]) = match archetype {
            "wanderatlas" => (
                "UPCOMING RESERVATIONS & PASSES",
                [
                    ("BOARDING PASS", "ANA NH007  \u{00b7}  SFO \u{2192} KIX", "Seat 14A  \u{00b7}  Gate G9  \u{00b7}  On Time", 0),
                    ("RYOKAN CHECK-IN", "Hoshinoya Kyoto Riverside", "Conf #KY-8842  \u{00b7}  15:00 Boat Transfer", 1),
                    ("DINING", "Pontocho Kappo Kaiseki", "19:30  \u{00b7}  Counter for 2  \u{00b7}  Confirmed", 2),
                ],
            ),
            "skypulse" => (
                "ATMOSPHERIC DETAILS & ALERTS",
                [
                    ("AIR QUALITY", "AQI 24  \u{00b7}  Clean Coastal Breeze", "PM2.5 5.8 \u{00b5}g/m\u{00b3}  \u{00b7}  Visibility 16 km", 0),
                    ("SOLAR & GOLDEN HOUR", "Sunrise 07:08  \u{00b7}  Sunset 16:52", "Golden Hour 16:14  \u{00b7}  UV Peak 13:30", 1),
                    ("MARINE SWELL", "NW 1.8m @ 13s  \u{00b7}  Water 14\u{00b0}C", "High Tide 11:42  \u{00b7}  Low Tide 18:19", 2),
                ],
            ),
            "parislumiere" => (
                "EDITOR'S PICKS NEARBY",
                [
                    ("BOULANGERIE", "Du Pain et des Id\u{00e9}es", "34 Rue Yves Toudic  \u{00b7}  Pistachio Escargot", 0),
                    ("MUSEUM", "Mus\u{00e9}e Rodin Sculpture Garden", "M13 Varenne  \u{00b7}  Open until 18:30", 1),
                    ("BOOKSHOP", "Shakespeare & Company", "37 Rue de la B\u{00fb}cherie  \u{00b7}  Left Bank", 2),
                ],
            ),
            "pulsewire" => (
                "DEEP-DIVE BRIEFINGS (TAP TO READ)",
                [
                    ("AI SYSTEMS", "Speculative Decoding on Mobile NPUs", "4.2x latency reduction with draft heads  \u{00b7}  4m read", 0),
                    ("RUST COMPILER", "Zero-Copy Wasm Component ABI 1.0", "38% faster incremental links  \u{00b7}  5m read", 1),
                    ("SILICON", "Inside Shared Tile-Memory GPUs", "Why bandwidth beats raw FLOPS on phones  \u{00b7}  6m read", 2),
                ],
            ),
            "habit_grid" => (
                "WEEKLY MOMENTUM & MILESTONES",
                [
                    ("STREAK RECORD", "14-Day Perfect Morning Chain", "92% monthly consistency  \u{00b7}  Top 5% personal best", 0),
                    ("NEXT RITUAL", "Evening Reflection & Reading", "Scheduled 21:15  \u{00b7}  15 min quiet block", 1),
                    ("WEEKLY SUMMARY", "26 / 28 Check-Ins Complete", "Zero missed workouts this week", 2),
                ],
            ),
            "pocket_ledger" => {
                if zh {
                    (
                        "最近消费记录",
                        [
                            ("生鲜买菜", "全食生鲜超市  \u{00b7}  -\u{00a5}68.40", "今天 12:14  \u{00b7}  手机支付  \u{00b7}  预算内", 0),
                            ("餐饮美食", "一兰豚骨拉面  \u{00b7}  -\u{00a5}29.00", "昨天 19:40  \u{00b7}  尾号 *4092", 1),
                            ("交通出行", "地铁公交卡充值  \u{00b7}  -\u{00a5}11.25", "昨天 08:22  \u{00b7}  自动续充", 2),
                        ],
                    )
                } else {
                    (
                        "RECENT TRANSACTIONS",
                        [
                            ("GROCERIES", "Whole Foods Market  \u{00b7}  -$68.40", "Today 12:14  \u{00b7}  Apple Pay  \u{00b7}  Under budget", 0),
                            ("DINING", "Marufuku Ramen  \u{00b7}  -$29.00", "Yesterday 19:40  \u{00b7}  Card *4092", 1),
                            ("TRANSIT", "Caltrain Clipper Pass  \u{00b7}  -$11.25", "Yesterday 08:22  \u{00b7}  Auto-reload", 2),
                        ],
                    )
                }
            }
            "focus_timer" => (
                "TODAY'S DEEP-WORK QUEUE",
                [
                    ("IN PROGRESS", "Ship Multi-Page App Templates", "2 of 3 blocks complete  \u{00b7}  50m logged", 0),
                    ("UP NEXT", "Profile 120Hz GPU Frame Pacing", "Estimated 25m  \u{00b7}  High priority", 1),
                    ("COMPLETED", "Audit 25 Artistic UX Styles", "Done 10:45  \u{00b7}  Avg score 96.0/100", 2),
                ],
            ),
            _ => (
                "RECOVERY & EVENING FLOW",
                [
                    ("READINESS 92/100", "HRV 68 ms  \u{00b7}  Resting HR 54 bpm", "Sleep 7h 48m  \u{00b7}  Optimal recovery window", 0),
                    ("GUIDED SESSION", "4-7-8 Evening Nervous System Reset", "5 min  \u{00b7}  Tap to open Breath Studio", 1),
                    ("JOURNAL NOTE", "Dec 5  \u{00b7}  Calm focus after morning walk", "Mood: Energized  \u{00b7}  Caffeine cutoff 14:00", 2),
                ],
            ),
        };

        if self.rect_visible(py, 22.0) {
            self.d.label(cx, rect(px, py, pw, 18.0), true, 10.5, th.muted, HAlign::Left, sec_title);
        }
        py += 24.0;

        for (tag, title, sub, idx) in cards {
            let h = 76.0;
            if self.rect_visible(py, h) {
                let cr = rect(px, py, pw, h);
                self.draw_themed_card(cx, cr, th, false);
                self.d.label(cx, rect(px + 12.0, py + 9.0, pw - 42.0, 14.0), true, 9.5, th.accent_a, HAlign::Left, tag);
                self.d.label_elided(cx, rect(px + 12.0, py + 26.0, pw - 38.0, 20.0), true, 13.5, th.ink, HAlign::Left, title);
                self.d.label_elided(cx, rect(px + 12.0, py + 48.0, pw - 38.0, 16.0), false, 11.0, th.muted, HAlign::Left, sub);
                self.d.label(cx, rect(px + pw - 26.0, py + 26.0, 16.0, 20.0), true, 15.0, th.muted, HAlign::Right, "\u{203a}");
                self.push_hit(cr, HitAction::OpenPreviewDetail(idx));
            }
            py += h + 10.0;
        }
        py + 12.0
    }

    // ------------------------------------------------------------------
    // 1. WanderAtlas Multi-Page Views (Itinerary, Packing, Wallet & FX)
    // ------------------------------------------------------------------
    fn draw_wanderatlas_page(
        &mut self,
        cx: &mut Cx2d,
        th: &PreviewTheme,
        tab: usize,
        px: f64,
        mut py: f64,
        pw: f64,
        fullscreen: bool,
    ) -> f64 {
        let trip_idx = self.preview_filter % 3;
        let trip_names = ["Kyoto 6d", "Amalfi 5d", "Iceland 7d"];
        let tw = (pw - 12.0) / 3.0;
        if self.rect_visible(py, 28.0) {
            for (i, tn) in trip_names.iter().enumerate() {
                let tr = rect(px + (i as f64) * (tw + 6.0), py, tw, 26.0);
                self.draw_themed_pill(cx, tr, th, i == trip_idx, tn, 10.5);
                self.push_hit(tr, HitAction::SetPreviewFilter(i));
            }
        }
        py += 34.0;

        match tab {
            1 => {
                // Itinerary Page
                if self.rect_visible(py, 22.0) {
                    let hdr = match trip_idx {
                        1 => "AMALFI COAST  \u{00b7}  DAY 1 ITINERARY",
                        2 => "ICELAND SOUTH COAST  \u{00b7}  DAY 3",
                        _ => "KYOTO HIGASHIYAMA  \u{00b7}  DAY 2",
                    };
                    self.d.label(cx, rect(px, py, pw, 18.0), true, 10.5, th.muted, HAlign::Left, hdr);
                }
                py += 22.0;

                let stops: [(&str, &str, &str, &str); 5] = match trip_idx {
                    1 => [
                        ("08:15", "Path of the Gods Ridge", "Bomerano \u{2192} Nocelle cliff trail", "Walk"),
                        ("12:30", "Ravello Lemon Terrace", "Fresh scialatielli & Amalfi view", "Food"),
                        ("15:30", "Villa Cimbrone Gardens", "Terrace of Infinity overlook", "Culture"),
                        ("18:15", "Positano Spiaggia Ferry", "Golden-hour coastal boat", "Transit"),
                        ("20:00", "Da Adolfo Waterfront", "Grilled catch & local white", "Dining"),
                    ],
                    2 => [
                        ("08:30", "Skogafoss Upper Trail", "20 waterfall canyon overlook", "Nature"),
                        ("11:45", "Vik Black Sand Bakery", "Warm rye bread & lamb soup", "Food"),
                        ("14:30", "Jokulsarlon Lagoon", "Floating glacier icebergs", "Nature"),
                        ("17:00", "Diamond Beach Walk", "Ice shards on basalt shore", "Walk"),
                        ("22:30", "Aurora Lookout Ridge", "KP-5 clear northern sky", "Night"),
                    ],
                    _ => [
                        ("07:30", "Arashiyama Bamboo Grove", "North Gate sunrise entry", "Walk"),
                        ("10:30", "Tenryu-ji Zen Garden", "Sogenchi pond veranda", "Culture"),
                        ("13:15", "Nishiki Market Tasting", "Matcha sweets & yuba skewers", "Food"),
                        ("16:45", "Kiyomizu-dera Dusk", "Wooden stage sunset vista", "Temple"),
                        ("19:30", "Pontocho Alley Kaiseki", "Counter seating confirmed", "Dining"),
                    ],
                };
                let limit = if fullscreen { 5 } else { 4 };
                for (i, (tm, title, note, tag)) in stops.iter().take(limit).enumerate() {
                    let h = if fullscreen { 68.0 } else { 62.0 };
                    if self.rect_visible(py, h) {
                        let done = self.is_checked(i as u32);
                        let sr = rect(px, py, pw, h);
                        self.draw_themed_card(cx, sr, th, done);
                        let ck = rect(px + 10.0, py + (h - 22.0) * 0.5, 22.0, 22.0);
                        self.d.rounded(
                            cx,
                            ck,
                            (th.radius * 0.45).max(3.0) as f64,
                            if done { th.accent_a } else { th.canvas },
                        );
                        if done {
                            self.d.label(cx, ck, true, 11.5, th.on_accent(), HAlign::Center, "\u{2713}");
                        }
                        self.push_hit(ck, HitAction::TogglePreviewCheck(i as u32));
                        self.d.label(cx, rect(px + 40.0, py + 9.0, 48.0, 15.0), true, 10.5, th.accent_a, HAlign::Left, tm);
                        self.d.label(cx, rect(px + pw - 66.0, py + 9.0, 56.0, 15.0), true, 9.5, th.muted, HAlign::Right, tag);
                        self.d.label_elided(cx, rect(px + 40.0, py + 25.0, pw - 62.0, 18.0), true, 13.0, th.ink, HAlign::Left, title);
                        self.d.label_elided(cx, rect(px + 40.0, py + 43.0, pw - 62.0, 15.0), false, 10.5, th.muted, HAlign::Left, note);
                        self.push_hit(rect(px + 38.0, py, pw - 38.0, h), HitAction::OpenPreviewDetail(i));
                    }
                    py += h + 8.0;
                }
            }
            2 => {
                // Packing List Page
                let items = [
                    ("Passport & JR Rail Pass", "Docs"),
                    ("Type-A Universal Adapter", "Tech"),
                    ("Packable Gore-Tex Shell", "Apparel"),
                    ("Walking Sneakers (Broken-In)", "Apparel"),
                    ("IC Suica Card & Yen Pouch", "Money"),
                    ("Mirrorless Camera + 2 Batteries", "Tech"),
                    ("Insulated 500ml Water Flask", "Gear"),
                    ("Pocket Notebook & Fountain Pen", "Personal"),
                ];
                let packed_n = (0..items.len()).filter(|i| self.is_checked((*i + 8) as u32)).count();
                let pct = ((packed_n as f64 / items.len() as f64) * 100.0).round() as u32;
                let hdr_h = 54.0;
                if self.rect_visible(py, hdr_h) {
                    let hr = rect(px, py, pw, hdr_h);
                    self.draw_themed_card(cx, hr, th, false);
                    let lbl = format!("PACKING READINESS  \u{00b7}  {packed_n}/{} ({pct}%)", items.len());
                    self.d.label(cx, rect(px + 12.0, py + 8.0, pw - 24.0, 16.0), true, 10.5, th.accent_a, HAlign::Left, &lbl);
                    self.d.rounded(cx, rect(px + 12.0, py + 32.0, pw - 24.0, 10.0), 4.0, th.canvas);
                    let fill_w = ((pw - 24.0) * (packed_n as f64 / items.len() as f64)).max(12.0);
                    self.d.rounded(cx, rect(px + 12.0, py + 32.0, fill_w, 10.0), 4.0, th.accent_a);
                }
                py += hdr_h + 10.0;

                let limit = if fullscreen { items.len() } else { 5 };
                for (i, (name, cat)) in items.iter().take(limit).enumerate() {
                    let h = 42.0;
                    if self.rect_visible(py, h) {
                        let bit = (i + 8) as u32;
                        let done = self.is_checked(bit);
                        let rr = rect(px, py, pw, h);
                        self.draw_themed_card(cx, rr, th, done);
                        let ck = rect(px + 10.0, py + 11.0, 20.0, 20.0);
                        self.d.rounded(cx, ck, 4.0, if done { th.accent_a } else { th.canvas });
                        if done {
                            self.d.label(cx, ck, true, 11.0, th.on_accent(), HAlign::Center, "\u{2713}");
                        }
                        self.d.label_elided(cx, rect(px + 38.0, py + 11.0, pw - 96.0, 20.0), true, 12.0, th.ink, HAlign::Left, name);
                        self.d.label(cx, rect(px + pw - 56.0, py + 12.0, 46.0, 18.0), true, 9.5, th.muted, HAlign::Right, cat);
                        self.push_hit(rr, HitAction::TogglePreviewCheck(bit));
                    }
                    py += h + 6.0;
                }
            }
            _ => {
                // Wallet & Live FX Page
                let amt_presets = [50u32, 100, 250, 500];
                let amt_idx = (self.preview_step as usize) % amt_presets.len();
                let amt = amt_presets[amt_idx];
                let aw = (pw - 18.0) / 4.0;
                if self.rect_visible(py, 28.0) {
                    for (i, a) in amt_presets.iter().enumerate() {
                        let ar = rect(px + (i as f64) * (aw + 6.0), py, aw, 26.0);
                        let s = format!("${a}");
                        self.draw_themed_pill(cx, ar, th, i == amt_idx, &s, 10.5);
                        self.push_hit(ar, HitAction::SetPreviewStep(i as u32));
                    }
                }
                py += 34.0;

                let fx_h = 92.0;
                if self.rect_visible(py, fx_h) {
                    let fxr = rect(px, py, pw, fx_h);
                    self.draw_themed_card(cx, fxr, th, true);
                    let (pair, conv, rate) = match trip_idx {
                        1 => ("USD \u{2192} EUR", format!("\u{20ac}{:.2}", amt as f64 * 0.924), "1 USD = 0.924 EUR  \u{00b7}  ECB Offline"),
                        2 => ("USD \u{2192} ISK", format!("kr {}", (amt as f64 * 136.8).round() as u32), "1 USD = 136.8 ISK  \u{00b7}  ECB Offline"),
                        _ => ("USD \u{2192} JPY", format!("\u{00a5}{}", (amt as f64 * 149.8).round() as u32), "1 USD = 149.8 JPY  \u{00b7}  ECB Offline"),
                    };
                    self.d.label(cx, rect(px + 12.0, py + 10.0, pw - 24.0, 15.0), true, 10.0, th.accent_a, HAlign::Left, pair);
                    let eq = format!("${amt}  =  {conv}");
                    self.d.label(cx, rect(px + 12.0, py + 30.0, pw - 24.0, 28.0), true, 22.0, th.ink, HAlign::Left, &eq);
                    self.d.label(cx, rect(px + 12.0, py + 64.0, pw - 24.0, 16.0), false, 10.5, th.muted, HAlign::Left, rate);
                }
                py += fx_h + 10.0;

                if self.rect_visible(py, 20.0) {
                    self.d.label(cx, rect(px, py, pw, 16.0), true, 10.0, th.muted, HAlign::Left, "TRIP BUDGET LEDGER ($2,080 / $2,800)");
                }
                py += 20.0;

                let expenses = [
                    ("Flights (ANA Nonstop)", "$890", 0.43),
                    ("Ryokan & Hotels (5 nights)", "$640", 0.31),
                    ("JR Rail & Transit Pass", "$335", 0.16),
                    ("Dining & Tea Houses", "$215", 0.10),
                ];
                let limit = if fullscreen { 4 } else { 3 };
                for (name, cost, frac) in expenses.iter().take(limit) {
                    let h = 48.0;
                    if self.rect_visible(py, h) {
                        let er = rect(px, py, pw, h);
                        self.draw_themed_card(cx, er, th, false);
                        self.d.label_elided(cx, rect(px + 12.0, py + 8.0, pw - 82.0, 16.0), true, 11.5, th.ink, HAlign::Left, name);
                        self.d.label(cx, rect(px + pw - 68.0, py + 8.0, 56.0, 16.0), true, 12.0, th.accent_a, HAlign::Right, cost);
                        self.d.rounded(cx, rect(px + 12.0, py + 30.0, pw - 24.0, 7.0), 3.0, th.canvas);
                        self.d.rounded(cx, rect(px + 12.0, py + 30.0, (pw - 24.0) * *frac, 7.0), 3.0, th.accent_a);
                    }
                    py += h + 7.0;
                }
            }
        }
        py + 12.0
    }

    // ------------------------------------------------------------------
    // 2. AuraFlow Multi-Page Views (Breathe, Rituals, Insights)
    // ------------------------------------------------------------------
    fn draw_auraflow_page(
        &mut self,
        cx: &mut Cx2d,
        th: &PreviewTheme,
        tab: usize,
        px: f64,
        mut py: f64,
        pw: f64,
        fullscreen: bool,
    ) -> f64 {
        match tab {
            1 => {
                // Guided Breathing Studio Page
                let modes = [
                    ("4-7-8 Calm", "Inhale 4s \u{00b7} Hold 7s \u{00b7} Exhale 8s", "Parasympathetic wind-down \u{00b7} 5 min"),
                    ("Box Focus", "Inhale 4s \u{00b7} Hold 4s \u{00b7} Out 4s \u{00b7} Hold 4s", "Pre-work steady clarity \u{00b7} 4 min"),
                    ("Sleep 4-8", "Inhale 4s \u{00b7} Soft Exhale 8s", "Lower heart rate before bed \u{00b7} 8 min"),
                ];
                let sel = self.preview_filter % 3;
                let mw = (pw - 12.0) / 3.0;
                if self.rect_visible(py, 28.0) {
                    for (i, (lbl, _, _)) in modes.iter().enumerate() {
                        let mr = rect(px + (i as f64) * (mw + 6.0), py, mw, 26.0);
                        self.draw_themed_pill(cx, mr, th, i == sel, lbl, 10.5);
                        self.push_hit(mr, HitAction::SetPreviewFilter(i));
                    }
                }
                py += 34.0;

                let pacer_h = if fullscreen { 176.0 } else { 150.0 };
                if self.rect_visible(py, pacer_h) {
                    let pr = rect(px, py, pw, pacer_h);
                    self.draw_themed_card(cx, pr, th, true);
                    let active_phase = match self.preview_step % 3 {
                        1 => ("HOLD", "7 seconds \u{00b7} Soft shoulders"),
                        2 => ("EXHALE", "8 seconds \u{00b7} Slow release"),
                        _ => ("INHALE", "4 seconds \u{00b7} Through nose"),
                    };
                    self.draw_icon_glyph(
                        cx,
                        rect(px + (pw - 76.0) * 0.5, py + 12.0, 76.0, 76.0),
                        1.0,
                        th.accent_a,
                        th.accent_b,
                        0.0,
                    );
                    self.d.label(cx, rect(px, py + 92.0, pw, 22.0), true, 16.0, th.ink, HAlign::Center, active_phase.0);
                    self.d.label(cx, rect(px, py + 114.0, pw, 16.0), false, 11.0, th.muted, HAlign::Center, active_phase.1);
                    if fullscreen {
                        let btn = rect(px + (pw - 140.0) * 0.5, py + 138.0, 140.0, 28.0);
                        self.draw_themed_pill(cx, btn, th, true, "Next Phase \u{2192}", 11.0);
                    }
                    self.push_hit(pr, HitAction::AddPreviewWater(1));
                }
                py += pacer_h + 10.0;

                if self.rect_visible(py, 18.0) {
                    self.d.label(cx, rect(px, py, pw, 16.0), true, 10.0, th.muted, HAlign::Left, "AMBIENT SOUNDSCAPES (TAP TO MIX)");
                }
                py += 20.0;

                let sounds = [
                    ("Kyoto Temple Rain", "Soft eaves & stone basin"),
                    ("Cedar Forest Wind", "Binaural 432Hz drone"),
                    ("Pacific Night Tide", "Slow 8-second wave swell"),
                ];
                let limit = if fullscreen { 3 } else { 2 };
                for (i, (sn, desc)) in sounds.iter().take(limit).enumerate() {
                    let h = 48.0;
                    if self.rect_visible(py, h) {
                        let bit = (i + 16) as u32;
                        let on = self.is_checked(bit);
                        let sr = rect(px, py, pw, h);
                        self.draw_themed_card(cx, sr, th, on);
                        self.d.label_elided(cx, rect(px + 12.0, py + 7.0, pw - 74.0, 18.0), true, 12.5, th.ink, HAlign::Left, sn);
                        self.d.label_elided(cx, rect(px + 12.0, py + 26.0, pw - 74.0, 15.0), false, 10.0, th.muted, HAlign::Left, desc);
                        let pill = rect(px + pw - 58.0, py + 13.0, 46.0, 22.0);
                        self.draw_themed_pill(cx, pill, th, on, if on { "ON" } else { "OFF" }, 9.5);
                        self.push_hit(sr, HitAction::TogglePreviewCheck(bit));
                    }
                    py += h + 8.0;
                }
            }
            2 => {
                // Daily Rituals & 7-Day Consistency Page
                let rits = [
                    ("07:15", "Morning Sunlight & Matcha", "14d streak"),
                    ("12:30", "20m Mindful Outdoor Walk", "9d streak"),
                    ("15:45", "Posture & Neck Mobility", "6d streak"),
                    ("21:00", "Screen-Free Reading Hour", "11d streak"),
                    ("21:45", "Magnesium & Herbal Tea", "8d streak"),
                ];
                let limit = if fullscreen { 5 } else { 4 };
                for (i, (tm, name, st)) in rits.iter().take(limit).enumerate() {
                    let h = 50.0;
                    if self.rect_visible(py, h) {
                        let done = self.is_checked(i as u32);
                        let rr = rect(px, py, pw, h);
                        self.draw_themed_card(cx, rr, th, done);
                        let ck = rect(px + 10.0, py + 14.0, 22.0, 22.0);
                        self.d.rounded(cx, ck, 5.0, if done { th.accent_a } else { th.canvas });
                        if done {
                            self.d.label(cx, ck, true, 11.5, th.on_accent(), HAlign::Center, "\u{2713}");
                        }
                        self.d.label(cx, rect(px + 40.0, py + 8.0, 46.0, 14.0), true, 9.5, th.accent_a, HAlign::Left, tm);
                        self.d.label(cx, rect(px + pw - 78.0, py + 8.0, 68.0, 14.0), true, 9.5, th.muted, HAlign::Right, st);
                        self.d.label_elided(cx, rect(px + 40.0, py + 24.0, pw - 54.0, 18.0), true, 12.5, th.ink, HAlign::Left, name);
                        self.push_hit(rr, HitAction::TogglePreviewCheck(i as u32));
                    }
                    py += h + 7.0;
                }

                // 7-day consistency mini chart
                let ch_h = 84.0;
                if self.rect_visible(py, ch_h) {
                    let cr = rect(px, py, pw, ch_h);
                    self.draw_themed_card(cx, cr, th, false);
                    self.d.label(cx, rect(px + 12.0, py + 8.0, pw - 24.0, 14.0), true, 9.5, th.muted, HAlign::Left, "7-DAY RITUAL CONSISTENCY  \u{00b7}  91%");
                    let days = [("M", 0.9), ("T", 1.0), ("W", 0.8), ("T", 1.0), ("F", 0.85), ("S", 0.95), ("S", 0.9)];
                    let bw = (pw - 24.0) / 7.0;
                    for (di, (dl, f)) in days.iter().enumerate() {
                        let bx = px + 12.0 + (di as f64) * bw;
                        let bh = 10.0 + *f * 28.0;
                        self.d.rounded(cx, rect(bx + (bw - 12.0) * 0.5, py + 62.0 - bh, 12.0, bh), 4.0, if di == 6 { th.accent_a } else { th.accent_b });
                        self.d.label(cx, rect(bx, py + 65.0, bw, 14.0), true, 9.5, th.muted, HAlign::Center, dl);
                    }
                }
                py += ch_h + 10.0;
            }
            _ => {
                // Insights & Journal Page
                let hw = (pw - 8.0) * 0.5;
                if self.rect_visible(py, 74.0) {
                    let c1 = rect(px, py, hw, 72.0);
                    self.draw_themed_card(cx, c1, th, false);
                    self.d.label(cx, rect(px + 10.0, py + 8.0, hw - 20.0, 14.0), true, 9.5, th.muted, HAlign::Left, "SLEEP QUALITY");
                    self.d.label(cx, rect(px + 10.0, py + 24.0, hw - 20.0, 24.0), true, 20.0, th.ink, HAlign::Left, "7h 48m");
                    self.d.label(cx, rect(px + 10.0, py + 50.0, hw - 20.0, 14.0), true, 10.0, th.accent_a, HAlign::Left, "91% Deep + REM");

                    let c2 = rect(px + hw + 8.0, py, hw, 72.0);
                    self.draw_themed_card(cx, c2, th, false);
                    self.d.label(cx, rect(c2.pos.x + 10.0, py + 8.0, hw - 20.0, 14.0), true, 9.5, th.muted, HAlign::Left, "AVG HRV (7D)");
                    self.d.label(cx, rect(c2.pos.x + 10.0, py + 24.0, hw - 20.0, 24.0), true, 20.0, th.ink, HAlign::Left, "68 ms");
                    self.d.label(cx, rect(c2.pos.x + 10.0, py + 50.0, hw - 20.0, 14.0), true, 10.0, th.accent_a, HAlign::Left, "+9 ms vs last wk");
                }
                py += 82.0;

                if self.rect_visible(py, 18.0) {
                    self.d.label(cx, rect(px, py, pw, 16.0), true, 10.0, th.muted, HAlign::Left, "DAILY REFLECTION JOURNAL");
                }
                py += 20.0;

                let entries = [
                    ("Dec 5  \u{00b7}  Energized", "Morning sunlight walk cleared fog immediately. Hit 2.25L before 17:00."),
                    ("Dec 4  \u{00b7}  Calm", "4-7-8 breathing before bed dropped resting HR to 53 bpm overnight."),
                    ("Dec 3  \u{00b7}  Steady", "No caffeine after 14:00 made evening reading effortless."),
                ];
                let limit = if fullscreen { 3 } else { 2 };
                for (i, (dt_s, body)) in entries.iter().take(limit).enumerate() {
                    let h = 68.0;
                    if self.rect_visible(py, h) {
                        let jr = rect(px, py, pw, h);
                        self.draw_themed_card(cx, jr, th, false);
                        self.d.label(cx, rect(px + 12.0, py + 8.0, pw - 24.0, 15.0), true, 10.5, th.accent_a, HAlign::Left, dt_s);
                        self.d.label_elided(cx, rect(px + 12.0, py + 26.0, pw - 24.0, 18.0), true, 12.0, th.ink, HAlign::Left, body);
                        self.d.label(cx, rect(px + 12.0, py + 46.0, pw - 24.0, 14.0), false, 10.0, th.muted, HAlign::Left, "Tap to open full entry \u{203a}");
                        self.push_hit(jr, HitAction::OpenPreviewDetail(i));
                    }
                    py += h + 8.0;
                }
            }
        }
        py + 12.0
    }

    // ------------------------------------------------------------------
    // 3. SkyPulse Multi-Page Views (7-Day, Air & UV, Cities)
    // ------------------------------------------------------------------
    fn draw_skypulse_page(
        &mut self,
        cx: &mut Cx2d,
        th: &PreviewTheme,
        tab: usize,
        px: f64,
        mut py: f64,
        pw: f64,
        fullscreen: bool,
    ) -> f64 {
        match tab {
            1 => {
                // 7-Day Forecast Page
                if self.rect_visible(py, 20.0) {
                    self.d.label(cx, rect(px, py, pw, 16.0), true, 10.5, th.muted, HAlign::Left, "7-DAY EXTENDED FORECAST (TAP DAY FOR DETAIL)");
                }
                py += 22.0;

                let days = [
                    ("Today", "Bright & Breezy", "0%", "13\u{00b0}", "22\u{00b0}", 0.22, 0.80),
                    ("Sun", "Sunny & Warm", "0%", "12\u{00b0}", "23\u{00b0}", 0.16, 0.88),
                    ("Mon", "Partly Cloudy", "15%", "14\u{00b0}", "20\u{00b0}", 0.28, 0.68),
                    ("Tue", "Coastal Showers", "65%", "11\u{00b0}", "17\u{00b0}", 0.12, 0.50),
                    ("Wed", "Clearing Skies", "20%", "10\u{00b0}", "18\u{00b0}", 0.08, 0.56),
                    ("Thu", "Crisp Sunshine", "5%", "13\u{00b0}", "21\u{00b0}", 0.22, 0.74),
                    ("Fri", "Golden Afternoon", "0%", "14\u{00b0}", "23\u{00b0}", 0.28, 0.88),
                ];
                let limit = if fullscreen { 7 } else { 5 };
                for (i, (day, cond, rain, lo, hi, s_f, w_f)) in days.iter().take(limit).enumerate() {
                    let h = 48.0;
                    if self.rect_visible(py, h) {
                        let dr = rect(px, py, pw, h);
                        self.draw_themed_card(cx, dr, th, i == 0);
                        self.d.label(cx, rect(px + 10.0, py + 7.0, 52.0, 16.0), true, 12.0, th.ink, HAlign::Left, day);
                        self.d.label_elided(cx, rect(px + 10.0, py + 25.0, 108.0, 14.0), false, 9.5, th.muted, HAlign::Left, cond);
                        self.d.label(cx, rect(px + 118.0, py + 14.0, 34.0, 18.0), true, 10.0, th.accent_a, HAlign::Center, rain);
                        self.d.label(cx, rect(px + 152.0, py + 14.0, 26.0, 18.0), false, 11.0, th.muted, HAlign::Right, lo);
                        let tx = px + 184.0;
                        let tw = (pw - 224.0).max(38.0);
                        self.d.rounded(cx, rect(tx, py + 20.0, tw, 6.0), 3.0, th.canvas);
                        self.d.rounded(cx, rect(tx + tw * *s_f, py + 20.0, (tw * (*w_f - *s_f)).max(10.0), 6.0), 3.0, th.accent_a);
                        self.d.label(cx, rect(px + pw - 36.0, py + 14.0, 28.0, 18.0), true, 11.5, th.ink, HAlign::Right, hi);
                        self.push_hit(dr, HitAction::OpenPreviewDetail(i));
                    }
                    py += h + 6.0;
                }
            }
            2 => {
                // Atmosphere & Air Quality Page
                let metrics = [
                    ("AIR QUALITY", "24 AQI", "Good  \u{00b7}  PM2.5 5.8 \u{00b5}g/m\u{00b3}"),
                    ("UV INDEX", "6 High", "Peak 13:30  \u{00b7}  SPF 30+"),
                    ("WIND & GUSTS", "14 kt WNW", "Gusts 21 kt  \u{00b7}  Bay breeze"),
                    ("BAROMETER", "1018 hPa", "Steady \u{2191}  \u{00b7}  Clear ridge"),
                    ("DEW POINT", "11\u{00b0}C", "58% RH  \u{00b7}  Crisp & dry"),
                    ("SUN & MOON", "07:08 / 16:52", "Waxing Gibbous 78%"),
                ];
                let hw = (pw - 8.0) * 0.5;
                let mh = 76.0;
                let limit = 6;
                for (i, (k, val, sub)) in metrics.iter().take(limit).enumerate() {
                    let col = i % 2;
                    let row = i / 2;
                    let mx = px + (col as f64) * (hw + 8.0);
                    let my = py + (row as f64) * (mh + 8.0);
                    if self.rect_visible(my, mh) {
                        let mr = rect(mx, my, hw, mh);
                        self.draw_themed_card(cx, mr, th, i == 0);
                        self.d.label(cx, rect(mx + 10.0, my + 8.0, hw - 20.0, 14.0), true, 9.0, th.accent_a, HAlign::Left, k);
                        self.d.label(cx, rect(mx + 10.0, my + 24.0, hw - 20.0, 24.0), true, 18.0, th.ink, HAlign::Left, val);
                        self.d.label_elided(cx, rect(mx + 10.0, my + 52.0, hw - 20.0, 14.0), false, 9.5, th.muted, HAlign::Left, sub);
                    }
                }
                py += ((limit.div_ceil(2)) as f64) * (mh + 8.0) + 6.0;
            }
            _ => {
                // World Cities Switcher Page
                if self.rect_visible(py, 20.0) {
                    self.d.label(cx, rect(px, py, pw, 16.0), true, 10.0, th.muted, HAlign::Left, "SAVED STATIONS (TAP TO SWITCH ACTIVE CITY)");
                }
                py += 22.0;

                let stations = [
                    ("San Francisco", "California, US  \u{00b7}  Bright & Breezy", "19\u{00b0}", 0u32),
                    ("Tokyo", "Kanto, JP  \u{00b7}  Crisp & Clear", "17\u{00b0}", 1),
                    ("Paris", "\u{00ce}le-de-France, FR  \u{00b7}  Partly Sunlit", "15\u{00b0}", 2),
                    ("Kyoto", "Kansai, JP  \u{00b7}  Autumn Breeze", "18\u{00b0}", 1),
                    ("Zurich", "Switzerland  \u{00b7}  Alpine Mist", "9\u{00b0}", 2),
                    ("Reykjavik", "Iceland  \u{00b7}  Passing Showers", "6\u{00b0}", 0),
                ];
                let active_c = (self.preview_step % 3) as usize;
                let limit = if fullscreen { 6 } else { 4 };
                for (i, (cname, reg, deg, step_val)) in stations.iter().take(limit).enumerate() {
                    let h = 56.0;
                    if self.rect_visible(py, h) {
                        let cr = rect(px, py, pw, h);
                        let is_on = i == active_c;
                        self.draw_themed_card(cx, cr, th, is_on);
                        self.d.label_elided(cx, rect(px + 12.0, py + 8.0, pw - 78.0, 20.0), true, 14.0, th.ink, HAlign::Left, cname);
                        self.d.label_elided(cx, rect(px + 12.0, py + 31.0, pw - 78.0, 15.0), false, 10.5, th.muted, HAlign::Left, reg);
                        self.d.label(cx, rect(px + pw - 62.0, py + 12.0, 50.0, 30.0), true, 22.0, th.accent_a, HAlign::Right, deg);
                        self.push_hit(cr, HitAction::SelectPreviewCity(*step_val));
                    }
                    py += h + 7.0;
                }
            }
        }
        py + 12.0
    }

    // ------------------------------------------------------------------
    // 4. Paris Lumiere Multi-Page Views (Walks, Phrases, Saved & Metro)
    // ------------------------------------------------------------------
    fn draw_parislumiere_page(
        &mut self,
        cx: &mut Cx2d,
        th: &PreviewTheme,
        tab: usize,
        px: f64,
        mut py: f64,
        pw: f64,
        fullscreen: bool,
    ) -> f64 {
        match tab {
            1 => {
                // Curated Seine Left Bank Walk Page
                let stops = [
                    ("01", "Pont Neuf", "Paris's oldest stone bridge  \u{00b7}  0.0 km"),
                    ("02", "Quai de Conti Bouquinistes", "Green riverside book stalls  \u{00b7}  0.6 km"),
                    ("03", "Rue de Seine Galleries", "Art prints & photography  \u{00b7}  1.2 km"),
                    ("04", "Caf\u{00e9} de Flore Terrace", "Morning espresso stop  \u{00b7}  1.8 km"),
                    ("05", "Jardin du Luxembourg", "Medici Fountain & green chairs  \u{00b7}  2.5 km"),
                    ("06", "Od\u{00e9}on Bookshops & Wine", "Evening aperitif finish  \u{00b7}  3.2 km"),
                ];
                let done_n = (0..stops.len()).filter(|i| self.is_checked((*i + 4) as u32)).count();
                if self.rect_visible(py, 22.0) {
                    let hdr = format!("LEFT BANK LITERARY WALK  \u{00b7}  {done_n}/{} STOPS", stops.len());
                    self.d.label(cx, rect(px, py, pw, 18.0), true, 10.0, th.accent_a, HAlign::Left, &hdr);
                }
                py += 22.0;

                let limit = if fullscreen { 6 } else { 4 };
                for (i, (num, title, sub)) in stops.iter().take(limit).enumerate() {
                    let h = 52.0;
                    if self.rect_visible(py, h) {
                        let bit = (i + 4) as u32;
                        let done = self.is_checked(bit);
                        let wr = rect(px, py, pw, h);
                        self.draw_themed_card(cx, wr, th, done);
                        let badge = rect(px + 10.0, py + 12.0, 28.0, 28.0);
                        self.d.rounded(cx, badge, (th.radius * 0.5).max(3.0) as f64, if done { th.accent_a } else { th.canvas });
                        self.d.label(cx, badge, true, 11.0, if done { th.on_accent() } else { th.ink }, HAlign::Center, if done { "\u{2713}" } else { num });
                        self.push_hit(badge, HitAction::TogglePreviewCheck(bit));
                        self.d.label_elided(cx, rect(px + 46.0, py + 9.0, pw - 74.0, 18.0), true, 13.0, th.ink, HAlign::Left, title);
                        self.d.label_elided(cx, rect(px + 46.0, py + 28.0, pw - 74.0, 15.0), false, 10.5, th.muted, HAlign::Left, sub);
                        self.d.label(cx, rect(px + pw - 22.0, py + 15.0, 14.0, 20.0), true, 14.0, th.muted, HAlign::Right, "\u{203a}");
                        self.push_hit(rect(px + 42.0, py, pw - 42.0, h), HitAction::OpenPreviewDetail(i));
                    }
                    py += h + 7.0;
                }
            }
            2 => {
                // Pocket French Phrasebook Page
                let phrases = [
                    ("CAF\u{00c9}", "Un caf\u{00e9} cr\u{00e8}me, s'il vous pla\u{00ee}t.", "One coffee with steamed milk  \u{00b7}  uhn kah-fay krem"),
                    ("DINING", "L'addition, s'il vous pla\u{00ee}t.", "The check, please  \u{00b7}  lah-dee-syohn"),
                    ("BAKERY", "Un croissant au beurre.", "One butter croissant  \u{00b7}  uhn krwah-sahn"),
                    ("M\u{00c9}TRO", "O\u{00f9} est la station la plus proche ?", "Where is the nearest Metro?  \u{00b7}  oo eh lah stah-syohn"),
                    ("POLITE", "C'\u{00e9}tait d\u{00e9}licieux, merci beaucoup.", "That was delicious, thank you  \u{00b7}  say-tay day-lee-syuh"),
                ];
                let limit = if fullscreen { 5 } else { 4 };
                for (cat, fr, en) in phrases.iter().take(limit) {
                    let h = 64.0;
                    if self.rect_visible(py, h) {
                        let pr = rect(px, py, pw, h);
                        self.draw_themed_card(cx, pr, th, false);
                        self.d.label(cx, rect(px + 12.0, py + 7.0, pw - 24.0, 13.0), true, 9.0, th.accent_a, HAlign::Left, cat);
                        self.d.label_elided(cx, rect(px + 12.0, py + 22.0, pw - 24.0, 19.0), true, 13.5, th.ink, HAlign::Left, fr);
                        self.d.label_elided(cx, rect(px + 12.0, py + 43.0, pw - 24.0, 14.0), false, 10.0, th.muted, HAlign::Left, en);
                    }
                    py += h + 7.0;
                }
            }
            _ => {
                // Saved Favorites & Metro Lines Page
                if self.rect_visible(py, 20.0) {
                    self.d.label(cx, rect(px, py, pw, 16.0), true, 10.0, th.muted, HAlign::Left, "SAVED PARIS FAVORITES");
                }
                py += 20.0;

                let favs = [
                    ("Place des Vosges", "Le Marais  \u{00b7}  M1 Saint-Paul"),
                    ("Caf\u{00e9} de Flore", "St-Germain  \u{00b7}  M4 Od\u{00e9}on"),
                    ("Mus\u{00e9}e Rodin Garden", "7th Arr.  \u{00b7}  M13 Varenne"),
                ];
                for (i, (name, sub)) in favs.iter().enumerate() {
                    let h = 48.0;
                    if self.rect_visible(py, h) {
                        let fr = rect(px, py, pw, h);
                        self.draw_themed_card(cx, fr, th, false);
                        self.d.label_elided(cx, rect(px + 12.0, py + 7.0, pw - 48.0, 18.0), true, 13.0, th.ink, HAlign::Left, name);
                        self.d.label_elided(cx, rect(px + 12.0, py + 26.0, pw - 48.0, 14.0), false, 10.0, th.muted, HAlign::Left, sub);
                        self.d.label(cx, rect(px + pw - 32.0, py + 12.0, 22.0, 22.0), true, 14.0, th.accent_a, HAlign::Right, "\u{2605}");
                        self.push_hit(fr, HitAction::OpenPreviewDetail(i));
                    }
                    py += h + 6.0;
                }
                py += 6.0;

                if self.rect_visible(py, 20.0) {
                    self.d.label(cx, rect(px, py, pw, 16.0), true, 10.0, th.muted, HAlign::Left, "ESSENTIAL M\u{00c9}TRO LINES");
                }
                py += 20.0;

                let lines = [
                    ("M1", "Louvre \u{00b7} Marais \u{00b7} Champs-\u{00c9}lys\u{00e9}es", rgb(0xF5, 0x9E, 0x0B)),
                    ("M4", "St-Germain \u{00b7} Od\u{00e9}on \u{00b7} Montparnasse", rgb(0x93, 0x33, 0xEA)),
                    ("M6", "Bir-Hakeim Eiffel View \u{00b7} Trocad\u{00e9}ro", rgb(0x10, 0xB9, 0x81)),
                ];
                let limit = if fullscreen { 3 } else { 2 };
                for (code, route, col) in lines.iter().take(limit) {
                    let h = 40.0;
                    if self.rect_visible(py, h) {
                        let lr = rect(px, py, pw, h);
                        self.draw_themed_card(cx, lr, th, false);
                        let badge = rect(px + 10.0, py + 9.0, 32.0, 22.0);
                        self.d.rounded(cx, badge, 11.0, *col);
                        self.d.label(cx, badge, true, 10.5, rgb(0xFF, 0xFF, 0xFF), HAlign::Center, code);
                        self.d.label_elided(cx, rect(px + 50.0, py + 10.0, pw - 60.0, 20.0), true, 11.5, th.ink, HAlign::Left, route);
                    }
                    py += h + 6.0;
                }
            }
        }
        py + 12.0
    }

    // ------------------------------------------------------------------
    // 5. PulseWire Multi-Page Views (Briefing, Topics, Saved)
    // ------------------------------------------------------------------
    fn draw_pulsewire_page(
        &mut self,
        cx: &mut Cx2d,
        th: &PreviewTheme,
        tab: usize,
        px: f64,
        mut py: f64,
        pw: f64,
        fullscreen: bool,
    ) -> f64 {
        match tab {
            1 => {
                // Daily AI Executive Briefing Page
                let hdr_h = 68.0;
                if self.rect_visible(py, hdr_h) {
                    let hr = rect(px, py, pw, hdr_h);
                    self.draw_themed_card(cx, hr, th, true);
                    self.d.label(cx, rect(px + 12.0, py + 9.0, pw - 24.0, 14.0), true, 9.5, th.accent_a, HAlign::Left, "EDITION #17  \u{00b7}  MORNING SYNTHESIS");
                    self.d.label_elided(cx, rect(px + 12.0, py + 26.0, pw - 24.0, 20.0), true, 14.5, th.ink, HAlign::Left, "Three Shifts Moving Silicon & AI Today");
                    self.d.label(cx, rect(px + 12.0, py + 47.0, pw - 24.0, 14.0), false, 10.0, th.muted, HAlign::Left, "3 min read  \u{00b7}  Synthesized from 142 top threads");
                }
                py += hdr_h + 10.0;

                let points = [
                    ("01  EDGE AI", "4-Bit Reasoning Crosses 120 tok/s on Phone NPUs", "Speculative draft heads double throughput at < 4W."),
                    ("02  RUST 1.97", "Parallel Wasm Component Linking Cuts CI 38%", "Zero-copy canonical ABI stabilizes across host runtimes."),
                    ("03  MOBILE GPU", "Shared Tile Memory Beats Raw FLOPS", "Eliminating off-chip FBO traffic saves 40% frame energy."),
                ];
                let limit = if fullscreen { 3 } else { 2 };
                for (i, (tag, head, sub)) in points.iter().take(limit).enumerate() {
                    let h = 76.0;
                    if self.rect_visible(py, h) {
                        let br = rect(px, py, pw, h);
                        self.draw_themed_card(cx, br, th, false);
                        self.d.label(cx, rect(px + 12.0, py + 8.0, pw - 24.0, 14.0), true, 9.5, th.accent_a, HAlign::Left, tag);
                        self.d.label_elided(cx, rect(px + 12.0, py + 25.0, pw - 36.0, 19.0), true, 13.0, th.ink, HAlign::Left, head);
                        self.d.label_elided(cx, rect(px + 12.0, py + 47.0, pw - 36.0, 16.0), false, 10.5, th.muted, HAlign::Left, sub);
                        self.d.label(cx, rect(px + pw - 22.0, py + 28.0, 14.0, 18.0), true, 14.0, th.muted, HAlign::Right, "\u{203a}");
                        self.push_hit(br, HitAction::OpenPreviewDetail(i));
                    }
                    py += h + 8.0;
                }
            }
            2 => {
                // Vertical Topic Channels Page
                let chans = [
                    ("Edge AI & NPUs", "42 stories today", "\u{25b2} +94%", 1u32),
                    ("Rust & Systems", "31 stories today", "\u{25b2} +72%", 2),
                    ("Silicon & Mobile GPUs", "24 stories today", "\u{25b2} +68%", 3),
                    ("Open Source & Wasm", "58 stories today", "\u{25b2} +51%", 0),
                    ("Robotics & Vision", "19 stories today", "\u{25b2} +63%", 1),
                ];
                let limit = if fullscreen { 5 } else { 4 };
                for (name, cnt, vel, topic_id) in chans.iter().take(limit) {
                    let h = 54.0;
                    if self.rect_visible(py, h) {
                        let cr = rect(px, py, pw, h);
                        self.draw_themed_card(cx, cr, th, false);
                        self.d.label_elided(cx, rect(px + 12.0, py + 8.0, pw - 86.0, 18.0), true, 13.0, th.ink, HAlign::Left, name);
                        self.d.label(cx, rect(px + 12.0, py + 28.0, pw - 86.0, 15.0), false, 10.5, th.muted, HAlign::Left, cnt);
                        self.d.label(cx, rect(px + pw - 74.0, py + 17.0, 62.0, 18.0), true, 11.0, th.accent_a, HAlign::Right, vel);
                        self.push_hit(cr, HitAction::SelectPreviewCity(*topic_id));
                    }
                    py += h + 7.0;
                }
            }
            _ => {
                // Offline Reading Queue Page
                if self.rect_visible(py, 20.0) {
                    self.d.label(cx, rect(px, py, pw, 16.0), true, 10.0, th.muted, HAlign::Left, "OFFLINE READING QUEUE  \u{00b7}  4 SAVED (14 MIN)");
                }
                py += 22.0;

                let saved = [
                    ("Open-Weight Reasoning Hits 120 tok/s", "arxiv.org  \u{00b7}  482 pts  \u{00b7}  4m read"),
                    ("Rust 1.97 Speeds Up Wasm Component Builds", "blog.rust-lang.org  \u{00b7}  318 pts  \u{00b7}  5m read"),
                    ("Inside Mobile Tile-Memory GPU Compilers", "chipsandcheese.com  \u{00b7}  245 pts  \u{00b7}  6m read"),
                    ("Writing Portable GLES 3.2 Shaders in Rust", "makepad.dev  \u{00b7}  198 pts  \u{00b7}  3m read"),
                ];
                let limit = if fullscreen { 4 } else { 3 };
                for (i, (title, meta)) in saved.iter().take(limit).enumerate() {
                    let h = 58.0;
                    if self.rect_visible(py, h) {
                        let sr = rect(px, py, pw, h);
                        self.draw_themed_card(cx, sr, th, false);
                        self.d.label_elided(cx, rect(px + 12.0, py + 9.0, pw - 36.0, 20.0), true, 12.5, th.ink, HAlign::Left, title);
                        self.d.label_elided(cx, rect(px + 12.0, py + 32.0, pw - 36.0, 15.0), false, 10.0, th.muted, HAlign::Left, meta);
                        self.d.label(cx, rect(px + pw - 22.0, py + 18.0, 14.0, 18.0), true, 14.0, th.accent_a, HAlign::Right, "\u{203a}");
                        self.push_hit(sr, HitAction::OpenPreviewDetail(i));
                    }
                    py += h + 7.0;
                }
            }
        }
        py + 12.0
    }

    // ------------------------------------------------------------------
    // 6–8. Habit Grid, Pocket Ledger, Focus Studio Multi-Page Views
    // ------------------------------------------------------------------
    fn draw_habit_page(
        &mut self,
        cx: &mut Cx2d,
        th: &PreviewTheme,
        tab: usize,
        px: f64,
        mut py: f64,
        pw: f64,
        fullscreen: bool,
    ) -> f64 {
        match tab {
            1 => {
                let habits = [
                    ("Morning Run \u{00b7} 20m", "07:00  \u{00b7}  14d streak"),
                    ("Read 20 Pages", "08:15  \u{00b7}  9d streak"),
                    ("Deep Mobility Stretch", "13:00  \u{00b7}  6d streak"),
                    ("Zero Sugar Afternoon", "15:00  \u{00b7}  11d streak"),
                    ("Evening Gratitude Log", "21:30  \u{00b7}  18d streak"),
                ];
                let limit = if fullscreen { 5 } else { 4 };
                for (i, (name, sub)) in habits.iter().take(limit).enumerate() {
                    let h = 52.0;
                    if self.rect_visible(py, h) {
                        let done = self.is_checked(i as u32);
                        let hr = rect(px, py, pw, h);
                        self.draw_themed_card(cx, hr, th, done);
                        let ck = rect(px + 10.0, py + 14.0, 22.0, 22.0);
                        self.d.rounded(cx, ck, 6.0, if done { th.accent_a } else { th.canvas });
                        if done {
                            self.d.label(cx, ck, true, 11.5, th.on_accent(), HAlign::Center, "\u{2713}");
                        }
                        self.d.label_elided(cx, rect(px + 40.0, py + 8.0, pw - 54.0, 18.0), true, 13.0, th.ink, HAlign::Left, name);
                        self.d.label_elided(cx, rect(px + 40.0, py + 28.0, pw - 54.0, 14.0), false, 10.5, th.muted, HAlign::Left, sub);
                        self.push_hit(hr, HitAction::TogglePreviewCheck(i as u32));
                    }
                    py += h + 7.0;
                }
            }
            2 => {
                let hw = (pw - 8.0) * 0.5;
                if self.rect_visible(py, 74.0) {
                    let c1 = rect(px, py, hw, 72.0);
                    self.draw_themed_card(cx, c1, th, true);
                    self.d.label(cx, rect(px + 10.0, py + 8.0, hw - 20.0, 14.0), true, 9.5, th.muted, HAlign::Left, "CURRENT STREAK");
                    self.d.label(cx, rect(px + 10.0, py + 26.0, hw - 20.0, 26.0), true, 22.0, th.accent_a, HAlign::Left, "14 Days");
                    let c2 = rect(px + hw + 8.0, py, hw, 72.0);
                    self.draw_themed_card(cx, c2, th, false);
                    self.d.label(cx, rect(c2.pos.x + 10.0, py + 8.0, hw - 20.0, 14.0), true, 9.5, th.muted, HAlign::Left, "30D CONSISTENCY");
                    self.d.label(cx, rect(c2.pos.x + 10.0, py + 26.0, hw - 20.0, 26.0), true, 22.0, th.ink, HAlign::Left, "92%");
                }
                py += 82.0;
                let ch = rect(px, py, pw, 118.0);
                self.draw_themed_card(cx, ch, th, false);
                self.d.label(cx, rect(px + 12.0, py + 10.0, pw - 24.0, 15.0), true, 10.0, th.muted, HAlign::Left, "WEEKLY COMPLETION BARS");
                let bars = [("Mon", 0.85), ("Tue", 1.0), ("Wed", 0.80), ("Thu", 1.0), ("Fri", 0.90), ("Sat", 1.0), ("Sun", 0.95)];
                let bw = (pw - 24.0) / 7.0;
                for (i, (d, f)) in bars.iter().enumerate() {
                    let bx = px + 12.0 + (i as f64) * bw;
                    let bh = 12.0 + *f * 50.0;
                    self.d.rounded(cx, rect(bx + (bw - 14.0) * 0.5, py + 94.0 - bh, 14.0, bh), 4.0, th.accent_a);
                    self.d.label(cx, rect(bx, py + 98.0, bw, 14.0), true, 9.5, th.muted, HAlign::Center, d);
                }
                py += 126.0;
            }
            _ => {
                let notes = [
                    ("Dec 5  \u{00b7}  5/5 Done", "Best morning run pace this month (5:12/km)."),
                    ("Dec 4  \u{00b7}  4/5 Done", "Finished chapter 6 before work, slept early."),
                    ("Dec 3  \u{00b7}  5/5 Done", "Zero afternoon slump after 15m mobility stretch."),
                ];
                let limit = if fullscreen { 3 } else { 2 };
                for (d, body) in notes.iter().take(limit) {
                    let nr = rect(px, py, pw, 64.0);
                    self.draw_themed_card(cx, nr, th, false);
                    self.d.label(cx, rect(px + 12.0, py + 8.0, pw - 24.0, 15.0), true, 10.5, th.accent_a, HAlign::Left, d);
                    self.d.label_elided(cx, rect(px + 12.0, py + 28.0, pw - 24.0, 22.0), true, 12.5, th.ink, HAlign::Left, body);
                    py += 72.0;
                }
            }
        }
        py + 12.0
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_ledger_page(
        &mut self,
        cx: &mut Cx2d,
        th: &PreviewTheme,
        tab: usize,
        px: f64,
        mut py: f64,
        pw: f64,
        fullscreen: bool,
        zh: bool,
    ) -> f64 {
        match tab {
            1 => {
                let txns = if zh {
                    [
                        ("全食生鲜超市", "生鲜买菜  \u{00b7}  今天 12:14", "-\u{00a5}68.40"),
                        ("蓝瓶精品咖啡", "餐饮咖啡  \u{00b7}  今天 08:42", "-\u{00a5}6.50"),
                        ("一兰豚骨拉面", "餐饮美食  \u{00b7}  昨天", "-\u{00a5}29.00"),
                        ("地铁公交卡充值", "交通出行  \u{00b7}  昨天", "-\u{00a5}11.25"),
                        ("云存储 Pro 会员", "数码订阅  \u{00b7}  12月3日", "-\u{00a5}12.00"),
                        ("健身房月卡", "健康运动  \u{00b7}  12月1日", "-\u{00a5}145.00"),
                    ]
                } else {
                    [
                        ("Whole Foods Market", "Groceries  \u{00b7}  Today 12:14", "-$68.40"),
                        ("Blue Bottle Coffee", "Dining  \u{00b7}  Today 08:42", "-$6.50"),
                        ("Marufuku Ramen", "Dining  \u{00b7}  Yesterday", "-$29.00"),
                        ("Caltrain Clipper", "Transit  \u{00b7}  Yesterday", "-$11.25"),
                        ("Cloud Storage Pro", "Tech  \u{00b7}  Dec 3", "-$12.00"),
                        ("Equinox Membership", "Health  \u{00b7}  Dec 1", "-$145.00"),
                    ]
                };
                let limit = if fullscreen { 6 } else { 4 };
                for (i, (merchant, meta, amt)) in txns.iter().take(limit).enumerate() {
                    let h = 50.0;
                    if self.rect_visible(py, h) {
                        let tr = rect(px, py, pw, h);
                        self.draw_themed_card(cx, tr, th, false);
                        self.d.label_elided(cx, rect(px + 12.0, py + 8.0, pw - 86.0, 18.0), true, 12.5, th.ink, HAlign::Left, merchant);
                        self.d.label_elided(cx, rect(px + 12.0, py + 28.0, pw - 86.0, 14.0), false, 10.0, th.muted, HAlign::Left, meta);
                        self.d.label(cx, rect(px + pw - 74.0, py + 15.0, 62.0, 18.0), true, 12.5, th.accent_a, HAlign::Right, amt);
                        self.push_hit(tr, HitAction::OpenPreviewDetail(i));
                    }
                    py += h + 6.0;
                }
            }
            2 => {
                let cats = if zh {
                    [
                        ("生鲜买菜", "\u{00a5}284 / \u{00a5}450", 0.63),
                        ("餐饮与咖啡", "\u{00a5}168 / \u{00a5}320", 0.52),
                        ("交通出行", "\u{00a5}76 / \u{00a5}180", 0.42),
                        ("数码与云服务", "\u{00a5}112 / \u{00a5}200", 0.56),
                    ]
                } else {
                    [
                        ("Groceries", "$284 / $450", 0.63),
                        ("Dining & Coffee", "$168 / $320", 0.52),
                        ("Transit & Fuel", "$76 / $180", 0.42),
                        ("Tech & Cloud", "$112 / $200", 0.56),
                    ]
                };
                let limit = if fullscreen { 4 } else { 3 };
                for (name, val, frac) in cats.iter().take(limit) {
                    let h = 58.0;
                    if self.rect_visible(py, h) {
                        let cr = rect(px, py, pw, h);
                        self.draw_themed_card(cx, cr, th, false);
                        self.d.label(cx, rect(px + 12.0, py + 10.0, pw - 110.0, 18.0), true, 12.5, th.ink, HAlign::Left, name);
                        self.d.label(cx, rect(px + pw - 104.0, py + 10.0, 92.0, 18.0), true, 11.5, th.accent_a, HAlign::Right, val);
                        self.d.rounded(cx, rect(px + 12.0, py + 36.0, pw - 24.0, 9.0), 4.5, th.canvas);
                        self.d.rounded(cx, rect(px + 12.0, py + 36.0, (pw - 24.0) * *frac, 9.0), 4.5, th.accent_a);
                    }
                    py += h + 8.0;
                }
            }
            _ => {
                let cr = rect(px, py, pw, 94.0);
                self.draw_themed_card(cx, cr, th, true);
                self.d.label(
                    cx,
                    rect(px + 12.0, py + 10.0, pw - 24.0, 14.0),
                    true,
                    10.0,
                    th.accent_a,
                    HAlign::Left,
                    if zh { "本月储蓄率" } else { "MONTHLY SAVINGS RATE" },
                );
                self.d.label(
                    cx,
                    rect(px + 12.0, py + 30.0, pw - 24.0, 30.0),
                    true,
                    26.0,
                    th.ink,
                    HAlign::Left,
                    if zh { "34.2%  (+\u{00a5}1,160)" } else { "34.2%  (+$1,160)" },
                );
                self.d.label(
                    cx,
                    rect(px + 12.0, py + 66.0, pw - 24.0, 16.0),
                    false,
                    10.5,
                    th.muted,
                    HAlign::Left,
                    if zh { "预计全年净储蓄 \u{00a5}13,920" } else { "Projected $13,920 annual net savings" },
                );
                py += 104.0;

                let bills = if zh {
                    [("光纤宽带  \u{00b7}  12月10日", "\u{00a5}65.00"), ("云盘与 GitHub  \u{00b7}  12月14日", "\u{00a5}14.99")]
                } else {
                    [("Fiber Internet  \u{00b7}  Dec 10", "$65.00"), ("iCloud + GitHub  \u{00b7}  Dec 14", "$14.99")]
                };
                for (b, v) in bills {
                    let br = rect(px, py, pw, 44.0);
                    self.draw_themed_card(cx, br, th, false);
                    self.d.label_elided(cx, rect(px + 12.0, py + 12.0, pw - 86.0, 18.0), true, 12.0, th.ink, HAlign::Left, b);
                    self.d.label(cx, rect(px + pw - 74.0, py + 12.0, 62.0, 18.0), true, 12.0, th.muted, HAlign::Right, v);
                    py += 50.0;
                }
            }
        }
        py + 12.0
    }

    fn draw_focus_page(
        &mut self,
        cx: &mut Cx2d,
        th: &PreviewTheme,
        tab: usize,
        px: f64,
        mut py: f64,
        pw: f64,
        fullscreen: bool,
    ) -> f64 {
        match tab {
            1 => {
                let tasks = [
                    ("Ship Multi-Page App Templates", "2/3 blocks  \u{00b7}  50 min"),
                    ("Profile 120Hz GPU Frame Pacing", "1 block  \u{00b7}  25 min"),
                    ("Draft Release Notes & Changelog", "1 block  \u{00b7}  25 min"),
                    ("Verify Offline Pre-Flight Gate", "Done  \u{00b7}  15 min"),
                ];
                let limit = if fullscreen { 4 } else { 3 };
                for (i, (title, sub)) in tasks.iter().take(limit).enumerate() {
                    let h = 54.0;
                    if self.rect_visible(py, h) {
                        let done = self.is_checked(i as u32);
                        let tr = rect(px, py, pw, h);
                        self.draw_themed_card(cx, tr, th, done);
                        let ck = rect(px + 10.0, py + 16.0, 22.0, 22.0);
                        self.d.rounded(cx, ck, 6.0, if done { th.accent_a } else { th.canvas });
                        if done {
                            self.d.label(cx, ck, true, 11.0, th.on_accent(), HAlign::Center, "\u{2713}");
                        }
                        self.d.label_elided(cx, rect(px + 40.0, py + 9.0, pw - 54.0, 18.0), true, 12.5, th.ink, HAlign::Left, title);
                        self.d.label_elided(cx, rect(px + 40.0, py + 29.0, pw - 54.0, 15.0), false, 10.5, th.muted, HAlign::Left, sub);
                        self.push_hit(tr, HitAction::TogglePreviewCheck(i as u32));
                    }
                    py += h + 7.0;
                }
            }
            2 => {
                let cr = rect(px, py, pw, 86.0);
                self.draw_themed_card(cx, cr, th, true);
                self.d.label(cx, rect(px + 12.0, py + 10.0, pw - 24.0, 14.0), true, 10.0, th.accent_a, HAlign::Left, "DEEP WORK TODAY");
                self.d.label(cx, rect(px + 12.0, py + 28.0, pw - 24.0, 28.0), true, 24.0, th.ink, HAlign::Left, "2h 15m  \u{00b7}  5 Blocks");
                self.d.label(cx, rect(px + 12.0, py + 60.0, pw - 24.0, 15.0), false, 10.5, th.muted, HAlign::Left, "Peak flow window: 09:30 \u{2013} 11:45 AM");
                py += 96.0;

                let wk = rect(px, py, pw, 108.0);
                self.draw_themed_card(cx, wk, th, false);
                self.d.label(cx, rect(px + 12.0, py + 8.0, pw - 24.0, 14.0), true, 9.5, th.muted, HAlign::Left, "7-DAY FOCUS HOURS (16.4H TOTAL)");
                let hrs = [("M", 0.7), ("T", 0.9), ("W", 0.65), ("T", 1.0), ("F", 0.8), ("S", 0.45), ("S", 0.6)];
                let bw = (pw - 24.0) / 7.0;
                for (i, (d, f)) in hrs.iter().enumerate() {
                    let bx = px + 12.0 + (i as f64) * bw;
                    let bh = 10.0 + *f * 46.0;
                    self.d.rounded(cx, rect(bx + (bw - 14.0) * 0.5, py + 84.0 - bh, 14.0, bh), 4.0, th.accent_a);
                    self.d.label(cx, rect(bx, py + 88.0, bw, 14.0), true, 9.5, th.muted, HAlign::Center, d);
                }
                py += 116.0;
            }
            _ => {
                let envs = [
                    ("Rain on Studio Glass", "Soft mid-frequency rain patter"),
                    ("Warm Brown Noise", "Blocks office & cafe chatter"),
                    ("Tokyo Vinyl Lo-Fi", "80 BPM instrumental dust & keys"),
                ];
                for (i, (name, sub)) in envs.iter().enumerate() {
                    let bit = (i + 20) as u32;
                    let on = self.is_checked(bit);
                    let er = rect(px, py, pw, 56.0);
                    self.draw_themed_card(cx, er, th, on);
                    self.d.label_elided(cx, rect(px + 12.0, py + 9.0, pw - 74.0, 18.0), true, 13.0, th.ink, HAlign::Left, name);
                    self.d.label_elided(cx, rect(px + 12.0, py + 30.0, pw - 74.0, 15.0), false, 10.0, th.muted, HAlign::Left, sub);
                    let pill = rect(px + pw - 58.0, py + 17.0, 46.0, 22.0);
                    self.draw_themed_pill(cx, pill, th, on, if on { "PLAY" } else { "OFF" }, 9.5);
                    self.push_hit(er, HitAction::TogglePreviewCheck(bit));
                    py += 64.0;
                }
            }
        }
        py + 12.0
    }

    // ------------------------------------------------------------------
    // Shared Drill-Down Detail Page (Every Template Has Real Sub-Pages!)
    // ------------------------------------------------------------------
    #[allow(clippy::too_many_arguments)]
    fn draw_preview_detail_page(
        &mut self,
        cx: &mut Cx2d,
        archetype: &str,
        th: &PreviewTheme,
        detail_idx: usize,
        px: f64,
        mut py: f64,
        pw: f64,
        fullscreen: bool,
        zh: bool,
    ) -> f64 {
        // Detail page back bar (`< Back` / `< 返回`)
        let back_r = rect(px, py, 86.0, 28.0);
        self.draw_themed_pill(
            cx,
            back_r,
            th,
            false,
            if zh { "\u{2039} 返回" } else { "\u{2039} Back" },
            11.5,
        );
        self.push_hit(back_r, HitAction::ClosePreviewDetail);
        let bit = (detail_idx.min(7) + 24) as u32;
        let saved = self.is_checked(bit);
        let save_r = rect(px + pw - 88.0, py, 88.0, 28.0);
        self.draw_themed_pill(
            cx,
            save_r,
            th,
            saved,
            if zh {
                if saved { "\u{2605} 已收藏" } else { "\u{2606} 收藏" }
            } else if saved {
                "\u{2605} Saved"
            } else {
                "\u{2606} Save"
            },
            11.0,
        );
        self.push_hit(save_r, HitAction::TogglePreviewCheck(bit));
        py += 36.0;

        let (eyebrow, title, subtitle, meta_a, meta_b, p1, p2, p3) = match archetype {
            "wanderatlas" => match detail_idx % 3 {
                1 => (
                    "RYOKAN RESERVATION  \u{00b7}  CONF #KY-8842",
                    "Hoshinoya Kyoto Riverside",
                    "Arashiyama Katsura River  \u{00b7}  Check-in 15:00",
                    "Private Wooden Boat Pier",
                    "Paid \u{00b7} Breakfast + Kaiseki",
                    "Arrive at Togetsukyo South Pier 10 minutes before your 15:00 river boat transfer.",
                    "Includes evening cedar-bath reservation at 20:30 and morning temple bell meditation.",
                    "Offline directions, Wi-Fi code, and concierge phone are saved locally for zero-roaming access.",
                ),
                2 => (
                    "DINING RESERVATION  \u{00b7}  19:30",
                    "Pontocho Kappo Kaiseki",
                    "Pontocho-dori Lane, Kyoto  \u{00b7}  2 Guests",
                    "Counter Seats 4 & 5",
                    "7-Course Autumn Menu",
                    "Seasonal matsutake broth, charcoal-seared sweetfish, and Uji matcha wagashi.",
                    "Walk 6 minutes north from Shijo-Kawaramachi Station Exit 1A along the lantern-lit alley.",
                    "Tap Save above to pin this booking card to your offline Trip Overview.",
                ),
                _ => (
                    "ITINERARY STOP  \u{00b7}  07:30 AM",
                    "Arashiyama Bamboo Grove",
                    "Ukyo Ward, Kyoto  \u{00b7}  22 min via JR Sagano Line",
                    "Best Light: 07:30 \u{2013} 08:30",
                    "Entry: Free  \u{00b7}  45 min walk",
                    "Enter through the quiet North Gate near Tenryu-ji to walk the towering bamboo corridor before crowds arrive.",
                    "Exit south toward Okochi Sanso Villa for hilltop garden tea overlooking the Katsura river gorge.",
                    "Next stop: Tenryu-ji Zen Garden (4 min walk east). Transit pass: IC Suica / JR Pass active.",
                ),
            },
            "skypulse" => (
                "EXTENDED DAY BREAKDOWN",
                if detail_idx == 3 { "Tuesday  \u{00b7}  Coastal Showers" } else { "Today  \u{00b7}  Bright & Breezy" },
                "High 22\u{00b0}C  \u{00b7}  Low 13\u{00b0}C  \u{00b7}  AQI 24 Good",
                "Wind: 14 kt WNW (Gusts 21)",
                "Golden Hour: 16:14  \u{00b7}  UV 6",
                "Morning (08h\u{2013}12h): 15\u{00b0}C rising cleanly to 19\u{00b0}C with light coastal haze clearing by 10:00.",
                "Afternoon (12h\u{2013}17h): Peak 22\u{00b0}C around 15:00 with crisp blue visibility across the bay.",
                "Evening (17h\u{2013}22h): Gentle drop to 15\u{00b0}C; bring a light windbreaker after sunset.",
            ),
            "parislumiere" => match detail_idx % 3 {
                1 => (
                    "LEFT BANK INSTITUTION  \u{00b7}  6TH ARR.",
                    "Caf\u{00e9} de Flore",
                    "172 Blvd Saint-Germain  \u{00b7}  M4 Od\u{00e9}on",
                    "Open Daily 07:30 \u{2013} 01:30",
                    "Order: Caf\u{00e9} Cr\u{00e8}me + Tartine",
                    "Take a corner wicker chair on the sunlit terrace before 08:45 for quiet people-watching.",
                    "Classic Art Deco interior upstairs with red banquettes and mahogany mirrors from 1887.",
                    "3-minute walk to Rue de Seine galleries and 7 minutes south to Jardin du Luxembourg.",
                ),
                2 => (
                    "SCULPTURE GARDEN  \u{00b7}  7TH ARR.",
                    "Mus\u{00e9}e Rodin & H\u{00f4}tel Biron",
                    "77 Rue de Varenne  \u{00b7}  M13 Varenne",
                    "Open Tue\u{2013}Sun 10:00 \u{2013} 18:30",
                    "Garden Ticket: \u{20ac}14",
                    "Three hectares of manicured rose gardens framing The Thinker and The Gates of Hell.",
                    "Stop at the shaded outdoor garden caf\u{00e9} beneath the chestnut trees before touring the mansion.",
                    "Direct gold-dome view of Les Invalides from the south reflecting pool.",
                ),
                _ => (
                    "ARCHITECTURAL GEM  \u{00b7}  LE MARAIS",
                    "Place des Vosges",
                    "4th Arrondissement  \u{00b7}  M1 Saint-Paul",
                    "Built 1605 \u{2013} 1612",
                    "Arcades  \u{00b7}  Victor Hugo House",
                    "Paris's oldest planned square: symmetrical red-brick pavilions, slate roofs, and vaulted galleries.",
                    "Browse independent galleries under the north arcade, then relax on the central linden-tree lawn.",
                    "Tip: Stop at Carette under the arcades for hot chocolate and macarons at dusk.",
                ),
            },
            "pulsewire" => match detail_idx % 3 {
                1 => (
                    "RUST & WASM BRIEFING  \u{00b7}  318 PTS",
                    "Rust 1.97 Speeds Up Wasm Component Builds",
                    "blog.rust-lang.org  \u{00b7}  5 min read  \u{00b7}  142 comments",
                    "Link Time: -38% Faster",
                    "Zero-Copy Component ABI",
                    "Key Signal: Parallel WIT interface lowering and incremental component linking drop rebuild loops below 900ms.",
                    "Engineering Impact: Sandboxed mobile plugins now load in < 12ms with strict capability manifests and zero GC pauses.",
                    "Top Community Takeaway: Teams migrating from JS bridges saw a 6x drop in cold-start memory overhead.",
                ),
                2 => (
                    "SILICON ARCHITECTURE  \u{00b7}  245 PTS",
                    "Inside Mobile Tile-Memory GPU Compilers",
                    "chipsandcheese.com  \u{00b7}  6 min read  \u{00b7}  98 comments",
                    "Tile SRAM: 4x Bandwidth",
                    "GLES 3.2 / Vulkan Mobile",
                    "Key Signal: Eliminating redundant off-screen FBO roundtrips keeps tile memory resident on-chip at 120Hz.",
                    "Shader Craft: Replacing per-pixel transcendental exp()/pow() chains with algebraic falloffs boosts CU occupancy 2.4x.",
                    "Top Community Takeaway: Event-driven 0-FPS idle loops double sustained thermal headroom on flagship phones.",
                ),
                _ => (
                    "EDGE AI BRIEFING  \u{00b7}  482 PTS",
                    "Open-Weight Reasoning Hits 120 tok/s on Edge",
                    "arxiv.org  \u{00b7}  4 min read  \u{00b7}  219 comments",
                    "Throughput: 120 tok/s",
                    "Power Draw: 3.8W Mobile NPU",
                    "Key Signal: Combining 4-bit group-wise quantization with speculative draft heads unlocks real-time reasoning offline.",
                    "Architecture: Shared KV-cache compression trims 32K context footprint to 1.4 GB on unified mobile LPDDR5X.",
                    "Top Community Takeaway: On-device voice-to-app generation now responds faster than cloud roundtrips.",
                ),
            },
            "pocket_ledger" if zh => (
                "账单消费详情  \u{00b7}  本地加密",
                "全食生鲜超市  \u{00b7}  -\u{00a5}68.40",
                "生鲜买菜  \u{00b7}  今天 12:14  \u{00b7}  手机支付",
                "预算状态：进度正常",
                "本月生鲜已用 63%",
                "所有记账记录均保存在设备本地沙盒，无网络依赖，支持一键中英文切换。",
                "本月餐饮与生鲜支出较上月下降 12%，预计本月底可结余 \u{00a5}1,160。",
                "点击顶部返回键可回到多页账本，或在底部切换总览/流水/预算/洞察。",
            ),
            _ if zh => (
                "项目详情与记录",
                "本地实时同步  \u{00b7}  中文界面",
                "已开启中文 / 双语界面  \u{00b7}  100% 本地离线运行",
                "状态：正常运行",
                "语言：中文 / 双语",
                "所有应用数据均保存在本地沙盒中，零延迟响应，并已同步写入 src/main.splash。",
                "点击顶部“运行 App”可直接安装并启动真实编译后的 Splash 应用。",
                "点击左上角返回可回到多页预览，或继续用语音添加更多功能。",
            ),
            _ => (
                "ITEM DETAIL & HISTORY",
                "Daily Activity & Insights",
                "Synced locally  \u{00b7}  100% offline storage",
                "Status: On Track",
                "Streak: 14 Days Active",
                "All records stay encrypted in your local device sandbox with instant zero-latency search.",
                "Weekly trend shows consistent morning momentum (+18% vs prior two weeks).",
                "Tap Back above to return to your multi-page view, or switch tabs below anytime.",
            ),
        };

        let card_h = if fullscreen { 340.0 } else { 290.0 };
        let cr = rect(px, py, pw, card_h);
        self.draw_themed_card(cx, cr, th, false);
        self.d.label(cx, rect(px + 14.0, py + 12.0, pw - 28.0, 15.0), true, 9.5, th.accent_a, HAlign::Left, eyebrow);
        self.d.label_elided(cx, rect(px + 14.0, py + 30.0, pw - 28.0, 24.0), true, 17.5, th.ink, HAlign::Left, title);
        self.d.label_elided(cx, rect(px + 14.0, py + 56.0, pw - 28.0, 16.0), false, 11.0, th.muted, HAlign::Left, subtitle);

        // Dual metadata chips
        let mw = (pw - 36.0) * 0.5;
        let m1 = rect(px + 14.0, py + 82.0, mw, 26.0);
        let m2 = rect(px + 22.0 + mw, py + 82.0, mw, 26.0);
        self.d.rounded(cx, m1, 6.0, th.canvas);
        self.d.label_elided(cx, rect(m1.pos.x + 6.0, m1.pos.y, mw - 12.0, 26.0), true, 10.0, th.ink, HAlign::Center, meta_a);
        self.d.rounded(cx, m2, 6.0, th.canvas);
        self.d.label_elided(cx, rect(m2.pos.x + 6.0, m2.pos.y, mw - 12.0, 26.0), true, 10.0, th.accent_a, HAlign::Center, meta_b);

        self.d.solid(cx, rect(px + 14.0, py + 118.0, pw - 28.0, 1.0), th.border);

        // Wrapped multi-paragraph realistic content
        let chars_per_line = ((pw - 28.0) / 6.6).clamp(32.0, 62.0) as usize;
        let mut ty = py + 128.0;
        for para in [p1, p2, p3] {
            for line in wrap_lines(para, chars_per_line, 2) {
                if ty + 16.0 > py + card_h - 10.0 {
                    break;
                }
                self.d.label_elided(cx, rect(px + 14.0, ty, pw - 28.0, 17.0), false, 11.5, th.ink, HAlign::Left, &line);
                ty += 18.0;
            }
            ty += 8.0;
        }
        py + card_h + 16.0
    }
}
