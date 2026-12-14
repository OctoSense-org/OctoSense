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
    pub(super) fn is_checked(&self, bit: u32) -> bool {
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

        // Smooth 260ms accent rim bloom on Style / Locale switch (zero hard-snap!)
        if let Some((fc, since)) = self.style_flash {
            let boost = (1.0 - (since.elapsed().as_secs_f32() / 0.26)).clamp(0.0, 1.0);
            if boost > 0.01 {
                self.d.solid(cx, screen, alpha(fc, 0.08 * boost));
                self.d.solid(cx, rect(screen.pos.x, screen.pos.y, screen.size.x, 3.0), alpha(fc, 0.85 * boost));
            }
        }

        let pad = 16.0;
        let content_w = (screen.size.x - pad * 2.0).min(560.0).max(280.0);
        let left = screen.pos.x + (screen.size.x - content_w) * 0.5;

        let top_bar_h = 44.0;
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
        let ai_pill_extra = if crate::system_chat::is_turn_active() && !self.is_project_building(&project.id) {
            46.0
        } else {
            0.0
        };
        let visible_h = (tab_bar_y - 12.0 - ai_pill_extra - body_top).max(1.0);
        self.max_scroll = (content_h - visible_h).max(0.0);
        self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll);

        // Opaque top safe-area backdrop + swallow barrier so scrolled cards never ghost-tap through chrome
        let top_cover = rect(screen.pos.x, screen.pos.y, screen.size.x, body_top - screen.pos.y - 2.0);
        self.d.solid(cx, top_cover, th.canvas);
        self.push_hit(top_cover, HitAction::Swallow);
        self.draw_fullscreen_return_bar(
            cx,
            project,
            left,
            top_bar_y,
            content_w,
            top_bar_h,
            archetype,
            active_variant,
            &th,
            t,
        );

        // Opaque bottom backdrop + swallow barrier + Native 4-Tab App Navigation Bar
        let bot_cover = rect(
            screen.pos.x,
            tab_bar_y - 10.0,
            screen.size.x,
            screen.pos.y + screen.size.y - (tab_bar_y - 10.0),
        );
        self.d.solid(cx, bot_cover, th.canvas);
        self.push_hit(bot_cover, HitAction::Swallow);
        let bar_r = rect(left, tab_bar_y, content_w, tab_bar_h);
        self.draw_app_tab_bar(cx, bar_r, archetype, &th, false, project.is_chinese());
    }

    /// Interactive Multi-Page Template Showcase (opened when browsing a template from Home):
    /// lets the user explore all 4 pages, drill into details, flip all 5 artistic UX styles,
    /// toggle Chinese/English live, speak or type a custom app request, or tap `Make App with Template`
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
        let zh = matches!(self.template_preview_locale.as_str(), "zh" | "bilingual");
        let title = if zh {
            templates::localized_template_title(Some(tpl.id), tpl.name, &self.template_preview_locale)
        } else {
            tpl.name.to_string()
        };

        // Lightweight ephemeral preview descriptor (zero disk I/O while browsing).
        let preview_proj = StudioProject {
            id: format!("preview-{archetype}"),
            app_id: format!("dev.studio.{}", archetype.replace('_', "-")),
            title,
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
            locale: self.template_preview_locale.clone(),
            recent_changes: Vec::new(),
        };

        self.d.solid(cx, screen, th.canvas);

        // Smooth 260ms accent rim bloom on Style / Locale switch in TemplatePreview!
        if let Some((fc, since)) = self.style_flash {
            let boost = (1.0 - (since.elapsed().as_secs_f32() / 0.26)).clamp(0.0, 1.0);
            if boost > 0.01 {
                self.d.solid(cx, screen, alpha(fc, 0.08 * boost));
                self.d.solid(cx, rect(screen.pos.x, screen.pos.y, screen.size.x, 3.0), alpha(fc, 0.85 * boost));
            }
        }

        let pad = 16.0;
        let content_w = (screen.size.x - pad * 2.0).min(560.0).max(280.0);
        let left = screen.pos.x + (screen.size.x - content_w) * 0.5;

        let top_bar_h = 44.0;
        let top_bar_y = screen.pos.y + safe_top;
        // Studio creation chrome sits at the VERY bottom (below the app's own 4-tab bar!)
        let cta_bar_h = 68.0;
        let cta_bar_y = screen.pos.y + screen.size.y - safe_bottom - cta_bar_h;
        let tab_bar_h = 48.0;
        let tab_bar_y = cta_bar_y - tab_bar_h - 10.0;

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
        let ai_pill_extra = if crate::system_chat::is_turn_active() { 46.0 } else { 0.0 };
        let visible_h = (tab_bar_y - 12.0 - ai_pill_extra - body_top).max(1.0);
        self.max_scroll = (content_h - visible_h).max(0.0);
        self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll);

        // Opaque top bar + swallow barrier: `< Templates` + live 5-style switcher + `中/EN` toggle
        let top_cover = rect(screen.pos.x, screen.pos.y, screen.size.x, body_top - screen.pos.y - 2.0);
        self.d.solid(cx, top_cover, th.canvas);
        self.push_hit(top_cover, HitAction::Swallow);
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
            zh,
        );

        // App's own 4-Tab Navigation Bar sits cleanly ABOVE Studio's docked Creation Chrome
        let tab_cover = rect(
            screen.pos.x,
            tab_bar_y - 8.0,
            screen.size.x,
            cta_bar_y - (tab_bar_y - 8.0),
        );
        self.d.solid(cx, tab_cover, th.canvas);
        self.push_hit(tab_cover, HitAction::Swallow);
        let bar_r = rect(left, tab_bar_y, content_w, tab_bar_h);
        self.draw_app_tab_bar(cx, bar_r, archetype, &th, false, zh);

        // Distinct Studio Creation Dock pinned at the bottom edge (clearly separate from app tabs!)
        let dock_cover = rect(
            screen.pos.x,
            cta_bar_y - 4.0,
            screen.size.x,
            screen.pos.y + screen.size.y - (cta_bar_y - 4.0),
        );
        self.d.solid(cx, dock_cover, rgb(0x0B, 0x11, 0x20));
        self.push_hit(dock_cover, HitAction::Swallow);
        self.d.solid(
            cx,
            rect(screen.pos.x, cta_bar_y - 4.0, screen.size.x, 1.0),
            alpha(rgb(0x38, 0xBD, 0xF8), 0.35),
        );
        self.draw_template_creation_bar(cx, left, cta_bar_y, tab_bar_y, content_w, cta_bar_h, &th, t);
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
        zh: bool,
    ) {
        let pill_bg = if th.is_dark {
            alpha(rgb(0xFF, 0xFF, 0xFF), 0.14)
        } else {
            alpha(rgb(0x0F, 0x17, 0x2A), 0.08)
        };

        // Left: `< Templates`
        let back_w = 108.0;
        let back_r = rect(x, y + 2.0, back_w, h - 4.0);
        self.draw_card_box(cx, back_r, 18.0, pill_bg, th.border, false);
        self.d.label(
            cx,
            back_r,
            true,
            12.0,
            th.ink,
            HAlign::Center,
            "\u{2039} Templates",
        );
        self.push_hit(back_r, HitAction::ExitFullScreenToTemplates);

        // Far right: live `中/EN` toggle pill right on Template Preview!
        let loc_w = 56.0;
        let loc_r = rect(x + w - loc_w, y + 2.0, loc_w, h - 4.0);
        self.draw_card_box(
            cx,
            loc_r,
            18.0,
            if zh { th.accent_a } else { th.card_fill() },
            if zh { th.accent_a } else { th.border },
            zh,
        );
        self.d.label(
            cx,
            loc_r,
            true,
            10.5,
            if zh { th.on_accent() } else { th.ink },
            HAlign::Center,
            if zh { "\u{4e2d}/EN" } else { "EN/\u{4e2d}" },
        );
        self.push_hit(loc_r, HitAction::ToggleTemplateLocale);

        // Center: Live 5-style switcher pill (now works on ALL 8 templates!)
        let mid_x = back_r.pos.x + back_w + 6.0;
        let mid_w = (loc_r.pos.x - mid_x - 6.0).max(76.0);
        let mid_r = rect(mid_x, y + 2.0, mid_w, h - 4.0);
        let variants = templates::styles_for_template(archetype);
        if let Some(v) = variant {
            if !variants.is_empty() {
                let idx = variants.iter().position(|it| it.id == v.id).unwrap_or(0) + 1;
                let lbl = format!("{} {idx}/{} \u{21bb}", v.short_label, variants.len());
                self.draw_card_box(cx, mid_r, 18.0, th.card_fill(), th.border, false);
                self.d.label_elided(
                    cx,
                    rect(mid_r.pos.x + 8.0, mid_r.pos.y, mid_w - 16.0, mid_r.size.y),
                    true,
                    11.0,
                    th.ink,
                    HAlign::Center,
                    &lbl,
                );
                self.push_hit(mid_r, HitAction::CyclePreviewStyle);
                return;
            }
        }
        let lbl = format!("{tpl_name} \u{00b7} 4 Pages");
        self.draw_card_box(cx, mid_r, 16.0, th.card_fill(), th.border, false);
        self.d.label_elided(
            cx,
            rect(mid_r.pos.x + 8.0, mid_r.pos.y, mid_w - 16.0, mid_r.size.y),
            true,
            11.0,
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
        tab_bar_y: f64,
        w: f64,
        h: f64,
        _th: &PreviewTheme,
        t: f32,
    ) {
        let white = rgb(0xFF, 0xFF, 0xFF);
        let cyan = rgb(0x38, 0xBD, 0xF8);

        // Subtle eyebrow clarifying this is a live template preview (not yet added to My Work)
        self.d.label(
            cx,
            rect(x, y + 2.0, w, 14.0),
            true,
            9.5,
            alpha(white, 0.62),
            HAlign::Center,
            "TEMPLATE PREVIEW  \u{00b7}  SPEAK, TYPE, OR TAP TO CREATE IN MY WORK",
        );

        let row_y = y + 19.0;
        let row_h = (h - 22.0).max(40.0);

        // Inline Text Composer Mode (`⌨ Type` active!)
        if self.input_focus == InputFocus::TemplatePrompt {
            let send_w = 78.0;
            let cancel_w = 34.0;
            let input_w = (w - send_w - cancel_w - 12.0).max(110.0);
            let ir = rect(x, row_y, input_w, row_h);
            self.draw_card_box(cx, ir, 16.0, rgb(0x16, 0x20, 0x35), cyan, true);
            let display = if self.template_prompt_draft.is_empty() {
                "Type e.g. Tokyo food / \u{4e2d}\u{6587}\u{8bb0}\u{8d26}\u{2026}|".to_string()
            } else {
                format!("{}|", self.template_prompt_draft)
            };
            self.d.label_elided(
                cx,
                rect(ir.pos.x + 12.0, ir.pos.y, (ir.size.x - 24.0).max(40.0), ir.size.y),
                false,
                12.0,
                if self.template_prompt_draft.is_empty() { alpha(white, 0.55) } else { white },
                HAlign::Left,
                &display,
            );
            self.push_hit(ir, HitAction::FocusTemplatePrompt);

            let sr = rect(ir.pos.x + input_w + 6.0, row_y, send_w, row_h);
            self.draw_grad_pill(cx, sr, 16.0, rgb(0x0E, 0xA5, 0xE9), rgb(0x25, 0x63, 0xEB));
            self.d.label(cx, sr, true, 12.0, white, HAlign::Center, "Create");
            self.push_hit(sr, HitAction::SubmitTemplatePrompt);

            let cr = rect(sr.pos.x + send_w + 6.0, row_y, cancel_w, row_h);
            self.d.rounded(cx, cr, 16.0, alpha(white, 0.14));
            self.d.label(cx, cr, true, 14.0, white, HAlign::Center, "\u{00d7}");
            self.push_hit(cr, HitAction::CancelTextInput);
            return;
        }

        let gap = 7.0;
        let type_w = 44.0;
        let voice_w = ((w - type_w - gap * 2.0) * 0.40).clamp(102.0, 148.0);
        let make_w = (w - type_w - voice_w - gap * 2.0).max(118.0);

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

        let vr = rect(x, row_y, voice_w, row_h);
        if recording {
            // Place voice hint cleanly ABOVE the 4-tab bar so it never occludes app tabs!
            let hint_r = rect(x, tab_bar_y - 36.0, w, 28.0);
            self.d.rounded(cx, hint_r, 14.0, alpha(rgb(0x0F, 0x17, 0x2A), 0.94));
            self.d.label_elided(
                cx,
                rect(hint_r.pos.x + 12.0, hint_r.pos.y, (hint_r.size.x - 24.0).max(80.0), 28.0),
                true,
                11.0,
                rgb(0xF8, 0xFA, 0xFC),
                HAlign::Center,
                "Listening \u{00b7} Say \"Make a Tokyo food app\" / \u{201c}\u{7528}\u{8fd9}\u{4e2a}\u{6a21}\u{7248}\u{505a}\u{4e00}\u{4e2a}xxx app\u{201d}",
            );
            self.push_hit(hint_r, HitAction::Swallow);

            self.d.rounded(cx, vr, 16.0, rgb(0xEF, 0x44, 0x44));
            let level = match &snap {
                VoiceSnapshot::Recording { level, .. } => (*level).max(0.25),
                _ => 0.4,
            };
            let weights = [0.45f32, 0.9, 1.0, 0.65];
            for (i, ws) in weights.iter().enumerate() {
                let bh = (7.0 + level * *ws * 15.0) as f64;
                let bx = vr.pos.x + 10.0 + (i as f64) * 5.0;
                self.d.rounded(
                    cx,
                    rect(bx, vr.pos.y + (vr.size.y - bh) * 0.5, 3.0, bh),
                    1.5,
                    white,
                );
            }
            let stop_w = (vr.size.x - 28.0).max(56.0);
            self.d.label_elided(
                cx,
                rect(vr.pos.x + 32.0, vr.pos.y, stop_w - 32.0, vr.size.y),
                true,
                11.0,
                white,
                HAlign::Left,
                "Done",
            );
            self.push_hit(rect(vr.pos.x, vr.pos.y, stop_w, vr.size.y), HitAction::TemplateStopVoice);

            let cancel_r = rect(vr.pos.x + vr.size.x - 28.0, vr.pos.y, 28.0, vr.size.y);
            self.d.label(cx, cancel_r, true, 13.5, alpha(white, 0.92), HAlign::Center, "\u{00d7}");
            self.push_hit(cancel_r, HitAction::TemplateCancelVoice);
        } else if busy {
            self.d.rounded(cx, vr, 16.0, rgb(0x4F, 0x46, 0xE5));
            self.d.label(cx, vr, true, 11.5, white, HAlign::Center, "Creating\u{2026}");
            self.push_hit(vr, HitAction::TemplateCancelVoice);
        } else {
            self.draw_card_box(cx, vr, 16.0, rgb(0x16, 0x20, 0x35), alpha(cyan, 0.55), false);
            self.draw_icon_glyph(
                cx,
                rect(vr.pos.x + 8.0, vr.pos.y + (vr.size.y - 20.0) * 0.5, 20.0, 20.0),
                6.0,
                cyan,
                rgb(0x81, 0x8C, 0xF8),
                t,
            );
            self.d.label_elided(
                cx,
                rect(vr.pos.x + 30.0, vr.pos.y, (vr.size.x - 36.0).max(38.0), vr.size.y),
                true,
                11.5,
                white,
                HAlign::Left,
                "Voice",
            );
            self.push_hit(vr, HitAction::TemplateSpeak);
        }

        // Middle compact `⌨` Type button so quiet-room users can type directly on any template!
        let tr = rect(x + voice_w + gap, row_y, type_w, row_h);
        self.draw_card_box(cx, tr, 16.0, rgb(0x16, 0x20, 0x35), alpha(white, 0.22), false);
        self.d.label(cx, tr, true, 13.0, white, HAlign::Center, "Aa");
        self.push_hit(tr, HitAction::FocusTemplatePrompt);

        // Right: Primary electric gradient CTA — `Make App with Template`
        let mr = rect(tr.pos.x + type_w + gap, row_y, make_w, row_h);
        self.draw_grad_pill(cx, mr, 16.0, rgb(0x0E, 0xA5, 0xE9), rgb(0x25, 0x63, 0xEB));
        self.d.label_elided(
            cx,
            rect(mr.pos.x + 8.0, mr.pos.y, (mr.size.x - 16.0).max(60.0), mr.size.y),
            true,
            12.0,
            white,
            HAlign::Center,
            "Make App with Template",
        );
        self.push_hit(mr, HitAction::MakeAppFromTemplate);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_fullscreen_return_bar(
        &mut self,
        cx: &mut Cx2d,
        project: &StudioProject,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        archetype: &str,
        variant: Option<&templates::StyleVariant>,
        th: &PreviewTheme,
        t: f32,
    ) {
        let pill_bg = if th.is_dark {
            alpha(rgb(0xFF, 0xFF, 0xFF), 0.14)
        } else {
            alpha(rgb(0x0F, 0x17, 0x2A), 0.08)
        };
        let pill_fg = th.ink;

        // Left: contextual `< My Work` / `< Templates` / `< Studio`
        let back_lbl = if self.opened_from_my_work {
            "\u{2039} My Work"
        } else if project.template_id.is_some() {
            "\u{2039} Templates"
        } else {
            "\u{2039} Studio"
        };
        let back_w = 96.0;
        let back_r = rect(x, y + 2.0, back_w, h - 4.0);
        self.draw_card_box(cx, back_r, 18.0, pill_bg, th.border, false);
        self.d.label_elided(cx, rect(back_r.pos.x + 6.0, back_r.pos.y, back_w - 12.0, back_r.size.y), true, 11.5, pill_fg, HAlign::Center, back_lbl);
        self.push_hit(back_r, HitAction::ExitFullScreenToTemplates);

        // Far right: `Edit` + compact green `Run ▶` + compact `中` locale toggle
        let edit_w = 48.0;
        let edit_r = rect(x + w - edit_w, y + 2.0, edit_w, h - 4.0);
        self.draw_card_box(cx, edit_r, 18.0, th.accent_a, th.accent_a, false);
        self.d.label(cx, edit_r, true, 11.5, th.on_accent(), HAlign::Center, "Edit");
        self.push_hit(edit_r, HitAction::ExitFullScreenToEditor);

        let run_w = 54.0;
        let run_r = rect(edit_r.pos.x - run_w - 4.0, y + 2.0, run_w, h - 4.0);
        self.draw_grad_pill(cx, run_r, 18.0, rgb(0x10, 0xB9, 0x81), rgb(0x05, 0x96, 0x69));
        self.d.label(cx, run_r, true, 11.0, rgb(0xFF, 0xFF, 0xFF), HAlign::Center, "Run \u{25b6}");
        self.push_hit(run_r, HitAction::InstallToHome);

        let zh = project.is_chinese();
        let loc_w = 34.0;
        let loc_r = rect(run_r.pos.x - loc_w - 4.0, y + 2.0, loc_w, h - 4.0);
        self.draw_card_box(
            cx,
            loc_r,
            18.0,
            if zh { th.accent_a } else { th.card_fill() },
            if zh { th.accent_a } else { th.border },
            zh,
        );
        self.d.label(
            cx,
            loc_r,
            true,
            10.5,
            if zh { th.on_accent() } else { th.ink },
            HAlign::Center,
            if zh { "\u{4e2d}" } else { "EN" },
        );
        self.push_hit(loc_r, HitAction::PolishChip("中文 / EN"));

        // Center: Live animated pulsing AI Building pill while AI builds this project, else UX Style switcher!
        let variants = templates::styles_for_template(archetype);
        let mid_x = back_r.pos.x + back_w + 5.0;
        let mid_w = (loc_r.pos.x - mid_x - 5.0).max(52.0);
        let mid_r = rect(mid_x, y + 2.0, mid_w, h - 4.0);
        if self.is_project_building(&project.id) {
            let secs = self
                .ai_build_started
                .map(|s| s.elapsed().as_secs())
                .unwrap_or(0);
            self.draw_grad_pill(cx, mid_r, 16.0, rgb(0x0E, 0xA5, 0xE9), rgb(0x63, 0x66, 0xF1));
            // Smooth ping-pong shimmer highlight + live animated dot wave inside the pill
            let ping = (0.5 - 0.5 * (t * 2.4).cos()) as f64;
            let glow_w = (mid_w * 0.34).clamp(18.0, 42.0);
            self.d.rounded(
                cx,
                rect(mid_r.pos.x + (mid_w - glow_w) * ping, mid_r.pos.y, glow_w, mid_r.size.y),
                16.0,
                alpha(rgb(0xFF, 0xFF, 0xFF), 0.18),
            );
            for di in 0..3 {
                let b = ((t * 5.0 - (di as f32) * 0.9).sin() * 0.5 + 0.5) as f64;
                self.d.rounded(
                    cx,
                    rect(mid_r.pos.x + 10.0 + (di as f64) * 6.0, mid_r.pos.y + 14.0 - b * 4.0, 4.0, 4.0),
                    2.0,
                    rgb(0xFF, 0xFF, 0xFF),
                );
            }
            let lbl = format!("AI {secs}s");
            self.d.label_elided(
                cx,
                rect(mid_r.pos.x + 28.0, mid_r.pos.y, (mid_w - 34.0).max(24.0), mid_r.size.y),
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
                let lbl = format!("{} {idx}/{} \u{21bb}", v.short_label, variants.len());
                self.draw_card_box(cx, mid_r, 16.0, th.card_fill(), th.border, false);
                self.d.label_elided(
                    cx,
                    rect(mid_r.pos.x + 6.0, mid_r.pos.y, (mid_w - 12.0).max(24.0), mid_r.size.y),
                    true,
                    11.0,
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
            11.5,
            th.muted,
            HAlign::Center,
            "Preview",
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
        // Smooth 180ms ease-out horizontal slide on tab switch / detail drill-down (0 when idle or reduce_motion!)
        let px = px + self.page_slide_dx();
        // If user drilled into a detail page, render that detail page cleanly with `< Back`.
        if let Some(detail_idx) = self.preview_detail {
            return self.draw_preview_detail_page(cx, project, archetype, th, detail_idx, px, py, pw, fullscreen, zh);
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
                    self.draw_preview_habit_grid(
                        cx,
                        project,
                        active_variant.unwrap_or(&templates::HABIT_STYLES[0]),
                        px,
                        py,
                        pw,
                    );
                    py + 370.0
                }
                "pocket_ledger" => {
                    self.draw_preview_pocket_ledger(
                        cx,
                        project,
                        active_variant.unwrap_or(&templates::LEDGER_STYLES[0]),
                        px,
                        py,
                        pw,
                        t,
                    );
                    py + 370.0
                }
                "focus_timer" => {
                    self.draw_preview_focus_timer(
                        cx,
                        project,
                        active_variant.unwrap_or(&templates::FOCUS_STYLES[0]),
                        px,
                        py,
                        pw,
                        t,
                    );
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

        // Tabs 1..=3: Anchor custom `project.title` cleanly at the top so renamed apps stay branded on every tab!
        let mut page_y = py;
        if self.rect_visible(page_y, 24.0) {
            let tab_lbl = preview_tabs_for_locale(archetype, zh)[tab];
            self.d.label_elided(cx, rect(px, page_y, (pw - 76.0).max(80.0), 20.0), true, 15.0, th.ink, HAlign::Left, &project.title);
            self.d.label(cx, rect(px + pw - 72.0, page_y + 2.0, 72.0, 16.0), true, 10.0, th.accent_a, HAlign::Right, tab_lbl);
        }
        page_y += 26.0;

        // Genuine multi-page app screens with rich fake data & drill-down links!
        match archetype {
            "wanderatlas" => self.draw_wanderatlas_page(cx, th, tab, px, page_y, pw, fullscreen, zh),
            "skypulse" => self.draw_skypulse_page(cx, th, tab, px, page_y, pw, fullscreen, zh),
            "parislumiere" => self.draw_parislumiere_page(cx, th, tab, px, page_y, pw, fullscreen, zh),
            "pulsewire" => self.draw_pulsewire_page(cx, th, tab, px, page_y, pw, fullscreen, zh),
            "habit_grid" => self.draw_habit_page(cx, th, tab, px, page_y, pw, fullscreen, zh),
            "pocket_ledger" => self.draw_ledger_page(cx, th, tab, px, page_y, pw, fullscreen, zh),
            "focus_timer" => self.draw_focus_page(cx, th, tab, px, page_y, pw, fullscreen, zh),
            _ => self.draw_auraflow_page(cx, th, tab, px, page_y, pw, fullscreen, t, zh),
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
            "wanderatlas" => if zh {
                (
                    "预订行程与电子票据",
                    [
                        ("登机牌", "ANA NH007  \u{00b7}  旧金山 \u{2192} 关西", "14A 靠窗  \u{00b7}  G9 登机口  \u{00b7}  准点", 0),
                        ("温泉旅馆", "虹夕诺雅 京都岚山", "确认号 #KY-8842  \u{00b7}  15:00 渡船接驳", 1),
                        ("晚餐预约", "先斗町割烹怀石", "19:30  \u{00b7}  吧台2位  \u{00b7}  已确认", 2),
                    ],
                )
            } else {
                (
                    "UPCOMING RESERVATIONS & PASSES",
                    [
                        ("BOARDING PASS", "ANA NH007  \u{00b7}  SFO \u{2192} KIX", "Seat 14A  \u{00b7}  Gate G9  \u{00b7}  On Time", 0),
                        ("RYOKAN CHECK-IN", "Hoshinoya Kyoto Riverside", "Conf #KY-8842  \u{00b7}  15:00 Boat Transfer", 1),
                        ("DINING", "Pontocho Kappo Kaiseki", "19:30  \u{00b7}  Counter for 2  \u{00b7}  Confirmed", 2),
                    ],
                )
            },
            "skypulse" => if zh {
                (
                    "气象详情与出行提醒",
                    [
                        ("空气质量", "AQI 24  \u{00b7}  空气清新优良", "PM2.5 5.8 \u{00b5}g/m\u{00b3}  \u{00b7}  能见度 16 公里", 0),
                        ("日出日落", "日出 07:08  \u{00b7}  日落 16:52", "黄金拍摄时刻 16:14  \u{00b7}  紫外线峰值 13:30", 1),
                        ("海风潮汐", "西北浪 1.8米  \u{00b7}  水温 14\u{00b0}C", "高潮 11:42  \u{00b7}  低潮 18:19", 2),
                    ],
                )
            } else {
                (
                    "ATMOSPHERIC DETAILS & ALERTS",
                    [
                        ("AIR QUALITY", "AQI 24  \u{00b7}  Clean Coastal Breeze", "PM2.5 5.8 \u{00b5}g/m\u{00b3}  \u{00b7}  Visibility 16 km", 0),
                        ("SOLAR & GOLDEN HOUR", "Sunrise 07:08  \u{00b7}  Sunset 16:52", "Golden Hour 16:14  \u{00b7}  UV Peak 13:30", 1),
                        ("MARINE SWELL", "NW 1.8m @ 13s  \u{00b7}  Water 14\u{00b0}C", "High Tide 11:42  \u{00b7}  Low Tide 18:19", 2),
                    ],
                )
            },
            "parislumiere" => if zh {
                (
                    "编辑精选 · 附近好去处",
                    [
                        ("法式烘焙", "Du Pain et des Id\u{00e9}es", "圣马丁运河旁  \u{00b7}  招牌开心果蜗牛卷", 0),
                        ("雕塑花园", "罗丹美术馆花园", "M13 Varenne  \u{00b7}  开放至 18:30", 1),
                        ("左岸书店", "莎士比亚书店", "塞纳河左岸  \u{00b7}  百年独立书店", 2),
                    ],
                )
            } else {
                (
                    "EDITOR'S PICKS NEARBY",
                    [
                        ("BOULANGERIE", "Du Pain et des Id\u{00e9}es", "34 Rue Yves Toudic  \u{00b7}  Pistachio Escargot", 0),
                        ("MUSEUM", "Mus\u{00e9}e Rodin Sculpture Garden", "M13 Varenne  \u{00b7}  Open until 18:30", 1),
                        ("BOOKSHOP", "Shakespeare & Company", "37 Rue de la B\u{00fb}cherie  \u{00b7}  Left Bank", 2),
                    ],
                )
            },
            "pulsewire" => if zh {
                (
                    "深度科技早报（点击阅读）",
                    [
                        ("端侧 AI", "手机 NPU 投机解码提速 4.2 倍", "离线推理延迟大幅降低  \u{00b7}  4分钟阅读", 0),
                        ("系统编程", "Rust Wasm 组件零拷贝接口", "增量链接提速 38%  \u{00b7}  5分钟阅读", 1),
                        ("芯片架构", "移动 GPU 片上缓存如何省电 40%", "带宽优势解析  \u{00b7}  6分钟阅读", 2),
                    ],
                )
            } else {
                (
                    "DEEP-DIVE BRIEFINGS (TAP TO READ)",
                    [
                        ("AI SYSTEMS", "Speculative Decoding on Mobile NPUs", "4.2x latency reduction with draft heads  \u{00b7}  4m read", 0),
                        ("RUST COMPILER", "Zero-Copy Wasm Component ABI 1.0", "38% faster incremental links  \u{00b7}  5m read", 1),
                        ("SILICON", "Inside Shared Tile-Memory GPUs", "Why bandwidth beats raw FLOPS on phones  \u{00b7}  6m read", 2),
                    ],
                )
            },
            "habit_grid" => if zh {
                (
                    "本周打卡趋势与里程碑",
                    [
                        ("连胜纪录", "14 天连续早起打卡", "月度完成率 92%  \u{00b7}  刷新个人最佳", 0),
                        ("下一项习惯", "晚间静心阅读 20 页", "预计 21:15  \u{00b7}  15 分钟无干扰时段", 1),
                        ("本周总结", "已完成 26 / 28 次打卡", "本周运动零缺席", 2),
                    ],
                )
            } else {
                (
                    "WEEKLY MOMENTUM & MILESTONES",
                    [
                        ("STREAK RECORD", "14-Day Perfect Morning Chain", "92% monthly consistency  \u{00b7}  Top 5% personal best", 0),
                        ("NEXT RITUAL", "Evening Reflection & Reading", "Scheduled 21:15  \u{00b7}  15 min quiet block", 1),
                        ("WEEKLY SUMMARY", "26 / 28 Check-Ins Complete", "Zero missed workouts this week", 2),
                    ],
                )
            },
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
            "focus_timer" => if zh {
                (
                    "今日深度专注清单",
                    [
                        ("进行中", "打磨多页应用交互体验", "已完成 2/3 轮  \u{00b7}  累计 50 分钟", 0),
                        ("下一项", "优化 120Hz 顺滑帧率", "预计 25 分钟  \u{00b7}  高优先级", 1),
                        ("已完成", "完成 40 套风格视觉评审", "10:45 完成  \u{00b7}  均分 96.0/100", 2),
                    ],
                )
            } else {
                (
                    "TODAY'S DEEP-WORK QUEUE",
                    [
                        ("IN PROGRESS", "Ship Multi-Page App Templates", "2 of 3 blocks complete  \u{00b7}  50m logged", 0),
                        ("UP NEXT", "Profile 120Hz GPU Frame Pacing", "Estimated 25m  \u{00b7}  High priority", 1),
                        ("COMPLETED", "Audit 40 Artistic UX Styles", "Done 10:45  \u{00b7}  Avg score 96.0/100", 2),
                    ],
                )
            },
            _ => if zh {
                (
                    "身心恢复与晚间节律",
                    [
                        ("状态评分 92/100", "HRV 68 ms  \u{00b7}  静息心率 54 bpm", "睡眠 7小时48分  \u{00b7}  恢复极佳", 0),
                        ("呼吸练习", "4-7-8 睡前神经放松引导", "5 分钟  \u{00b7}  点击进入呼吸练习", 1),
                        ("每日随笔", "12月5日  \u{00b7}  晨间散步后思路清晰", "心情：充沛  \u{00b7}  14:00 后无咖啡因", 2),
                    ],
                )
            } else {
                (
                    "RECOVERY & EVENING FLOW",
                    [
                        ("READINESS 92/100", "HRV 68 ms  \u{00b7}  Resting HR 54 bpm", "Sleep 7h 48m  \u{00b7}  Optimal recovery window", 0),
                        ("GUIDED SESSION", "4-7-8 Evening Nervous System Reset", "5 min  \u{00b7}  Tap to open Breath Studio", 1),
                        ("JOURNAL NOTE", "Dec 5  \u{00b7}  Calm focus after morning walk", "Mood: Energized  \u{00b7}  Caffeine cutoff 14:00", 2),
                    ],
                )
            },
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
                self.push_hit(cr, HitAction::OpenPreviewDetail(200 + idx));
            }
            py += h + 10.0;
        }
        py + 12.0
    }

    // ------------------------------------------------------------------
    // 1. WanderAtlas Multi-Page Views (Itinerary, Packing, Wallet & FX)
    // ------------------------------------------------------------------
    #[allow(clippy::too_many_arguments)]
    fn draw_wanderatlas_page(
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
        let trip_idx = self.preview_filter % 3;
        let trip_names = if zh {
            ["京都 6日", "阿马尔菲 5日", "冰岛 7日"]
        } else {
            ["Kyoto 6d", "Amalfi 5d", "Iceland 7d"]
        };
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
                    let hdr = match (zh, trip_idx) {
                        (true, 1) => "阿马尔菲海岸  \u{00b7}  第 1 天行程",
                        (true, 2) => "冰岛南部环线  \u{00b7}  第 3 天行程",
                        (true, _) => "京都东山古道  \u{00b7}  第 2 天行程",
                        (false, 1) => "AMALFI COAST  \u{00b7}  DAY 1 ITINERARY",
                        (false, 2) => "ICELAND SOUTH COAST  \u{00b7}  DAY 3",
                        (false, _) => "KYOTO HIGASHIYAMA  \u{00b7}  DAY 2",
                    };
                    self.d.label(cx, rect(px, py, pw, 18.0), true, 10.5, th.muted, HAlign::Left, hdr);
                }
                py += 22.0;

                let stops: [(&str, &str, &str, &str); 5] = match (zh, trip_idx) {
                    (true, 1) => [
                        ("08:15", "众神之路悬崖徒步", "俯瞰阿马尔菲蔚蓝海岸线", "徒步"),
                        ("12:30", "拉韦洛柠檬露台午餐", "现做意面配海景露台", "美食"),
                        ("15:30", "辛布隆别墅花园", "无穷露台绝佳机位", "文化"),
                        ("18:15", "波西塔诺日落渡船", "海上黄金时刻航线", "交通"),
                        ("20:00", "海滨炭烤海鲜晚餐", "当地白葡萄酒配鲜鱼", "晚餐"),
                    ],
                    (true, 2) => [
                        ("08:30", "斯科加瀑布上方步道", "穿越 20 座峡谷瀑布群", "自然"),
                        ("11:45", "维克镇黑沙滩烘焙屋", "暖心羊肉汤与黑麦面包", "美食"),
                        ("14:30", "杰古沙龙冰河湖", "近距离观赏蓝色漂浮冰山", "自然"),
                        ("17:00", "钻石沙滩日落漫步", "黑沙滩上的晶莹碎冰", "漫步"),
                        ("22:30", "极光观测高地", "KP-5 晴朗夜空极光预警", "夜景"),
                    ],
                    (true, _) => [
                        ("07:30", "岚山竹林小径清晨", "避开人潮的北门晨光", "漫步"),
                        ("10:30", "天龙寺曹源池庭园", "古刹枯山水与红叶回廊", "文化"),
                        ("13:15", "锦市场地道美食巡礼", "宇治抹茶甜品与豆皮串", "美食"),
                        ("16:45", "清水寺悬空舞台日落", "俯瞰京都古城晚霞", "古寺"),
                        ("19:30", "先斗町割烹怀石料理", "吧台席位已确认预约", "晚餐"),
                    ],
                    (false, 1) => [
                        ("08:15", "Path of the Gods Ridge", "Bomerano \u{2192} Nocelle cliff trail", "Walk"),
                        ("12:30", "Ravello Lemon Terrace", "Fresh scialatielli & Amalfi view", "Food"),
                        ("15:30", "Villa Cimbrone Gardens", "Terrace of Infinity overlook", "Culture"),
                        ("18:15", "Positano Spiaggia Ferry", "Golden-hour coastal boat", "Transit"),
                        ("20:00", "Da Adolfo Waterfront", "Grilled catch & local white", "Dining"),
                    ],
                    (false, 2) => [
                        ("08:30", "Skogafoss Upper Trail", "20 waterfall canyon overlook", "Nature"),
                        ("11:45", "Vik Black Sand Bakery", "Warm rye bread & lamb soup", "Food"),
                        ("14:30", "Jokulsarlon Lagoon", "Floating glacier icebergs", "Nature"),
                        ("17:00", "Diamond Beach Walk", "Ice shards on basalt shore", "Walk"),
                        ("22:30", "Aurora Lookout Ridge", "KP-5 clear northern sky", "Night"),
                    ],
                    (false, _) => [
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
                        self.push_hit(rect(px + 38.0, py, pw - 38.0, h), HitAction::OpenPreviewDetail(100 + trip_idx * 10 + i));
                    }
                    py += h + 8.0;
                }
            }
            2 => {
                // Packing List Page
                let items = if zh {
                    [
                        ("护照与 JR 铁路通票", "证件"),
                        ("全球通用转换插头", "数码"),
                        ("轻便防水冲锋衣", "衣物"),
                        ("舒适耐走运动鞋", "衣物"),
                        ("交通西瓜卡与日元零钱", "支付"),
                        ("微单相机 + 两块备用电池", "摄影"),
                        ("500ml 轻量化保温杯", "随身"),
                        ("口袋手账与钢笔", "日常"),
                    ]
                } else {
                    [
                        ("Passport & JR Rail Pass", "Docs"),
                        ("Type-A Universal Adapter", "Tech"),
                        ("Packable Gore-Tex Shell", "Apparel"),
                        ("Walking Sneakers (Broken-In)", "Apparel"),
                        ("IC Suica Card & Yen Pouch", "Money"),
                        ("Mirrorless Camera + 2 Batteries", "Tech"),
                        ("Insulated 500ml Water Flask", "Gear"),
                        ("Pocket Notebook & Fountain Pen", "Personal"),
                    ]
                };
                let packed_n = (0..items.len()).filter(|i| self.is_checked((*i + 8) as u32)).count();
                let pct = ((packed_n as f64 / items.len() as f64) * 100.0).round() as u32;
                let hdr_h = 54.0;
                if self.rect_visible(py, hdr_h) {
                    let hr = rect(px, py, pw, hdr_h);
                    self.draw_themed_card(cx, hr, th, false);
                    let lbl = if zh {
                        format!("行李打包进度  \u{00b7}  {packed_n}/{} ({pct}%)", items.len())
                    } else {
                        format!("PACKING READINESS  \u{00b7}  {packed_n}/{} ({pct}%)", items.len())
                    };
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
                        let s = if zh { format!("\u{00a5}{a}") } else { format!("${a}") };
                        self.draw_themed_pill(cx, ar, th, i == amt_idx, &s, 10.5);
                        self.push_hit(ar, HitAction::SetPreviewStep(i as u32));
                    }
                }
                py += 34.0;

                let fx_h = 92.0;
                if self.rect_visible(py, fx_h) {
                    let fxr = rect(px, py, pw, fx_h);
                    self.draw_themed_card(cx, fxr, th, true);
                    let (pair, eq, rate) = if zh {
                        match trip_idx {
                            1 => (
                                "CNY \u{2192} EUR",
                                format!("\u{00a5}{amt}  =  \u{20ac}{:.2}", amt as f64 * 0.128),
                                "离线参考汇率  \u{00b7}  1 CNY = 0.128 EUR",
                            ),
                            2 => (
                                "CNY \u{2192} ISK",
                                format!("\u{00a5}{amt}  =  kr {}", (amt as f64 * 19.2).round() as u32),
                                "离线参考汇率  \u{00b7}  1 CNY = 19.2 ISK",
                            ),
                            _ => (
                                "CNY \u{2192} JPY",
                                format!("\u{00a5}{amt}  =  JP\u{00a5}{}", (amt as f64 * 21.2).round() as u32),
                                "离线参考汇率  \u{00b7}  1 CNY = 21.2 JPY",
                            ),
                        }
                    } else {
                        match trip_idx {
                            1 => (
                                "USD \u{2192} EUR",
                                format!("${amt}  =  \u{20ac}{:.2}", amt as f64 * 0.924),
                                "1 USD = 0.924 EUR  \u{00b7}  Offline Reference",
                            ),
                            2 => (
                                "USD \u{2192} ISK",
                                format!("${amt}  =  kr {}", (amt as f64 * 136.8).round() as u32),
                                "1 USD = 136.8 ISK  \u{00b7}  Offline Reference",
                            ),
                            _ => (
                                "USD \u{2192} JPY",
                                format!("${amt}  =  \u{00a5}{}", (amt as f64 * 149.8).round() as u32),
                                "1 USD = 149.8 JPY  \u{00b7}  Offline Reference",
                            ),
                        }
                    };
                    self.d.label(cx, rect(px + 12.0, py + 10.0, pw - 24.0, 15.0), true, 10.0, th.accent_a, HAlign::Left, pair);
                    self.d.label(cx, rect(px + 12.0, py + 30.0, pw - 24.0, 28.0), true, 22.0, th.ink, HAlign::Left, &eq);
                    self.d.label(cx, rect(px + 12.0, py + 64.0, pw - 24.0, 16.0), false, 10.5, th.muted, HAlign::Left, rate);
                }
                py += fx_h + 10.0;

                if self.rect_visible(py, 20.0) {
                    self.d.label(
                        cx,
                        rect(px, py, pw, 16.0),
                        true,
                        10.0,
                        th.muted,
                        HAlign::Left,
                        if zh { "旅行预算账本（已用 $2,080 / $2,800）" } else { "TRIP BUDGET LEDGER ($2,080 / $2,800)" },
                    );
                }
                py += 20.0;

                let expenses = if zh {
                    [
                        ("往返直飞机票 (ANA)", "$890", 0.43),
                        ("京都温泉旅馆 (5晚)", "$640", 0.31),
                        ("JR 铁路与城际交通", "$335", 0.16),
                        ("地道餐饮与茶屋", "$215", 0.10),
                    ]
                } else {
                    [
                        ("Flights (ANA Nonstop)", "$890", 0.43),
                        ("Ryokan & Hotels (5 nights)", "$640", 0.31),
                        ("JR Rail & Transit Pass", "$335", 0.16),
                        ("Dining & Tea Houses", "$215", 0.10),
                    ]
                };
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
    #[allow(clippy::too_many_arguments)]
    fn draw_auraflow_page(
        &mut self,
        cx: &mut Cx2d,
        th: &PreviewTheme,
        tab: usize,
        px: f64,
        mut py: f64,
        pw: f64,
        fullscreen: bool,
        t: f32,
        zh: bool,
    ) -> f64 {
        match tab {
            1 => {
                // Keep breathing Zen rings alive smoothly while viewing Breathe tab!
                self.ensure_motion_frame(cx.cx);
                let modes = if zh {
                    [
                        ("4-7-8 舒缓", "吸气 4秒 \u{00b7} 屏息 7秒 \u{00b7} 呼气 8秒", "放松神经 \u{00b7} 5分钟"),
                        ("箱式专注", "吸气 4秒 \u{00b7} 屏息 4秒 \u{00b7} 呼气 4秒", "工作前定神 \u{00b7} 4分钟"),
                        ("睡前 4-8", "吸气 4秒 \u{00b7} 缓呼 8秒", "睡前降心率 \u{00b7} 8分钟"),
                    ]
                } else {
                    [
                        ("4-7-8 Calm", "Inhale 4s \u{00b7} Hold 7s \u{00b7} Exhale 8s", "Parasympathetic wind-down \u{00b7} 5 min"),
                        ("Box Focus", "Inhale 4s \u{00b7} Hold 4s \u{00b7} Out 4s \u{00b7} Hold 4s", "Pre-work steady clarity \u{00b7} 4 min"),
                        ("Sleep 4-8", "Inhale 4s \u{00b7} Soft Exhale 8s", "Lower heart rate before bed \u{00b7} 8 min"),
                    ]
                };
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
                    let active_phase = match (sel, self.preview_step % 3) {
                        (1, 1) => (if zh { "屏息" } else { "HOLD" }, if zh { "4秒 \u{00b7} 保持专注" } else { "4 seconds \u{00b7} Steady focus" }),
                        (1, 2) => (if zh { "呼气" } else { "EXHALE" }, if zh { "4秒 \u{00b7} 匀速吐气" } else { "4 seconds \u{00b7} Even release" }),
                        (2, 1) => (if zh { "轻停" } else { "PAUSE" }, if zh { "2秒 \u{00b7} 放松双肩" } else { "2 seconds \u{00b7} Relax jaw" }),
                        (2, 2) => (if zh { "慢呼" } else { "SLOW EXHALE" }, if zh { "8秒 \u{00b7} 准备入眠" } else { "8 seconds \u{00b7} Drift to sleep" }),
                        (_, 1) => (if zh { "屏息" } else { "HOLD" }, if zh { "7秒 \u{00b7} 放松双肩" } else { "7 seconds \u{00b7} Soft shoulders" }),
                        (_, 2) => (if zh { "呼气" } else { "EXHALE" }, if zh { "8秒 \u{00b7} 缓慢吐气" } else { "8 seconds \u{00b7} Slow release" }),
                        _ => (if zh { "吸气" } else { "INHALE" }, if zh { "4秒 \u{00b7} 用鼻深吸" } else { "4 seconds \u{00b7} Through nose" }),
                    };
                    self.draw_icon_glyph(
                        cx,
                        rect(px + (pw - 76.0) * 0.5, py + 12.0, 76.0, 76.0),
                        1.0,
                        th.accent_a,
                        th.accent_b,
                        t,
                    );
                    self.d.label(cx, rect(px, py + 92.0, pw, 22.0), true, 16.0, th.ink, HAlign::Center, active_phase.0);
                    self.d.label(cx, rect(px, py + 114.0, pw, 16.0), false, 11.0, th.muted, HAlign::Center, active_phase.1);
                    if fullscreen {
                        let btn = rect(px + (pw - 140.0) * 0.5, py + 138.0, 140.0, 28.0);
                        self.draw_themed_pill(cx, btn, th, true, if zh { "下一节拍 \u{2192}" } else { "Next Phase \u{2192}" }, 11.0);
                    }
                    self.push_hit(pr, HitAction::AddPreviewWater(1));
                }
                py += pacer_h + 10.0;

                if self.rect_visible(py, 18.0) {
                    self.d.label(cx, rect(px, py, pw, 16.0), true, 10.0, th.muted, HAlign::Left, if zh { "白噪音环境音（点击混音）" } else { "AMBIENT SOUNDSCAPES (TAP TO MIX)" });
                }
                py += 20.0;

                let sounds = if zh {
                    [
                        ("京都古寺细雨", "屋檐滴水与石钵回响"),
                        ("雪松林间微风", "432Hz 轻柔舒缓白噪"),
                        ("太平洋夜潮声", "8秒缓慢海浪呼吸律动"),
                    ]
                } else {
                    [
                        ("Kyoto Temple Rain", "Soft eaves & stone basin"),
                        ("Cedar Forest Wind", "Binaural 432Hz drone"),
                        ("Pacific Night Tide", "Slow 8-second wave swell"),
                    ]
                };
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
                        self.draw_themed_pill(cx, pill, th, on, if on { if zh { "开启" } else { "ON" } } else if zh { "关闭" } else { "OFF" }, 9.5);
                        self.push_hit(sr, HitAction::TogglePreviewCheck(bit));
                    }
                    py += h + 8.0;
                }
            }
            2 => {
                // Daily Rituals & 7-Day Consistency Page
                let rits = if zh {
                    [
                        ("07:15", "晨间阳光与热抹茶", "连续 14 天"),
                        ("12:30", "20 分钟户外正念散步", "连续 9 天"),
                        ("15:45", "肩颈体态舒展放松", "连续 6 天"),
                        ("21:00", "无屏幕静心阅读一小时", "连续 11 天"),
                        ("21:45", "花草助眠茶与晚安记录", "连续 8 天"),
                    ]
                } else {
                    [
                        ("07:15", "Morning Sunlight & Matcha", "14d streak"),
                        ("12:30", "20m Mindful Outdoor Walk", "9d streak"),
                        ("15:45", "Posture & Neck Mobility", "6d streak"),
                        ("21:00", "Screen-Free Reading Hour", "11d streak"),
                        ("21:45", "Magnesium & Herbal Tea", "8d streak"),
                    ]
                };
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
                    self.d.label(cx, rect(px + 12.0, py + 8.0, pw - 24.0, 14.0), true, 9.5, th.muted, HAlign::Left, if zh { "7日习惯完成率  \u{00b7}  91%" } else { "7-DAY RITUAL CONSISTENCY  \u{00b7}  91%" });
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
                    self.d.label(cx, rect(px + 10.0, py + 8.0, hw - 20.0, 14.0), true, 9.5, th.muted, HAlign::Left, if zh { "睡眠质量" } else { "SLEEP QUALITY" });
                    self.d.label(cx, rect(px + 10.0, py + 24.0, hw - 20.0, 24.0), true, 20.0, th.ink, HAlign::Left, if zh { "7小时48分" } else { "7h 48m" });
                    self.d.label(cx, rect(px + 10.0, py + 50.0, hw - 20.0, 14.0), true, 10.0, th.accent_a, HAlign::Left, if zh { "91% 深睡+REM" } else { "91% Deep + REM" });

                    let c2 = rect(px + hw + 8.0, py, hw, 72.0);
                    self.draw_themed_card(cx, c2, th, false);
                    self.d.label(cx, rect(c2.pos.x + 10.0, py + 8.0, hw - 20.0, 14.0), true, 9.5, th.muted, HAlign::Left, if zh { "7日均值 HRV" } else { "AVG HRV (7D)" });
                    self.d.label(cx, rect(c2.pos.x + 10.0, py + 24.0, hw - 20.0, 24.0), true, 20.0, th.ink, HAlign::Left, "68 ms");
                    self.d.label(cx, rect(c2.pos.x + 10.0, py + 50.0, hw - 20.0, 14.0), true, 10.0, th.accent_a, HAlign::Left, if zh { "较上周 +9 ms" } else { "+9 ms vs last wk" });
                }
                py += 82.0;

                if self.rect_visible(py, 18.0) {
                    self.d.label(cx, rect(px, py, pw, 16.0), true, 10.0, th.muted, HAlign::Left, if zh { "每日身心随笔" } else { "DAILY REFLECTION JOURNAL" });
                }
                py += 20.0;

                let entries = if zh {
                    [
                        ("12月5日  \u{00b7}  精力充沛", "清晨阳光散步后头脑清醒，17点前完成 2.25L 饮水。"),
                        ("12月4日  \u{00b7}  内心平静", "睡前 4-7-8 呼吸练习让夜间静息心率降至 53 bpm。"),
                        ("12月3日  \u{00b7}  节奏平稳", "下午2点后停喝咖啡，晚间阅读非常轻松。"),
                    ]
                } else {
                    [
                        ("Dec 5  \u{00b7}  Energized", "Morning sunlight walk cleared fog immediately. Hit 2.25L before 17:00."),
                        ("Dec 4  \u{00b7}  Calm", "4-7-8 breathing before bed dropped resting HR to 53 bpm overnight."),
                        ("Dec 3  \u{00b7}  Steady", "No caffeine after 14:00 made evening reading effortless."),
                    ]
                };
                let limit = if fullscreen { 3 } else { 2 };
                for (i, (dt_s, body)) in entries.iter().take(limit).enumerate() {
                    let h = 68.0;
                    if self.rect_visible(py, h) {
                        let jr = rect(px, py, pw, h);
                        self.draw_themed_card(cx, jr, th, false);
                        self.d.label(cx, rect(px + 12.0, py + 8.0, pw - 24.0, 15.0), true, 10.5, th.accent_a, HAlign::Left, dt_s);
                        self.d.label_elided(cx, rect(px + 12.0, py + 26.0, pw - 24.0, 18.0), true, 12.0, th.ink, HAlign::Left, body);
                        self.d.label(cx, rect(px + 12.0, py + 46.0, pw - 24.0, 14.0), false, 10.0, th.muted, HAlign::Left, if zh { "点击阅读完整记录 \u{203a}" } else { "Tap to open full entry \u{203a}" });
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
    #[allow(clippy::too_many_arguments)]
    fn draw_skypulse_page(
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
                // 7-Day Forecast Page
                if self.rect_visible(py, 20.0) {
                    self.d.label(cx, rect(px, py, pw, 16.0), true, 10.5, th.muted, HAlign::Left, if zh { "未来 7 日天气预报（点击查看详情）" } else { "7-DAY EXTENDED FORECAST (TAP DAY FOR DETAIL)" });
                }
                py += 22.0;

                let days = if zh {
                    [
                        ("今天", "晴朗微风", "0%", "13\u{00b0}", "22\u{00b0}", 0.22, 0.80),
                        ("周日", "阳光温暖", "0%", "12\u{00b0}", "23\u{00b0}", 0.16, 0.88),
                        ("周一", "局部多云", "15%", "14\u{00b0}", "20\u{00b0}", 0.28, 0.68),
                        ("周二", "沿海阵雨", "65%", "11\u{00b0}", "17\u{00b0}", 0.12, 0.50),
                        ("周三", "雨过天晴", "20%", "10\u{00b0}", "18\u{00b0}", 0.08, 0.56),
                        ("周四", "清爽晴空", "5%", "13\u{00b0}", "21\u{00b0}", 0.22, 0.74),
                        ("周五", "午后暖阳", "0%", "14\u{00b0}", "23\u{00b0}", 0.28, 0.88),
                    ]
                } else {
                    [
                        ("Today", "Bright & Breezy", "0%", "13\u{00b0}", "22\u{00b0}", 0.22, 0.80),
                        ("Sun", "Sunny & Warm", "0%", "12\u{00b0}", "23\u{00b0}", 0.16, 0.88),
                        ("Mon", "Partly Cloudy", "15%", "14\u{00b0}", "20\u{00b0}", 0.28, 0.68),
                        ("Tue", "Coastal Showers", "65%", "11\u{00b0}", "17\u{00b0}", 0.12, 0.50),
                        ("Wed", "Clearing Skies", "20%", "10\u{00b0}", "18\u{00b0}", 0.08, 0.56),
                        ("Thu", "Crisp Sunshine", "5%", "13\u{00b0}", "21\u{00b0}", 0.22, 0.74),
                        ("Fri", "Golden Afternoon", "0%", "14\u{00b0}", "23\u{00b0}", 0.28, 0.88),
                    ]
                };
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
                let metrics = if zh {
                    [
                        ("空气质量", "24 优", "PM2.5 5.8 \u{00b5}g/m\u{00b3}  \u{00b7}  清新"),
                        ("紫外线", "6 较强", "峰值 13:30  \u{00b7}  建议防晒"),
                        ("风速阵风", "14节 西北风", "阵风 21 节  \u{00b7}  海湾微风"),
                        ("气压", "1018 hPa", "平稳上升 \u{2191}  \u{00b7}  晴朗高压"),
                        ("体感露点", "11\u{00b0}C", "湿度 58%  \u{00b7}  舒适干爽"),
                        ("日出日落", "07:08 / 16:52", "盈凸月 78%"),
                    ]
                } else {
                    [
                        ("AIR QUALITY", "24 AQI", "Good  \u{00b7}  PM2.5 5.8 \u{00b5}g/m\u{00b3}"),
                        ("UV INDEX", "6 High", "Peak 13:30  \u{00b7}  SPF 30+"),
                        ("WIND & GUSTS", "14 kt WNW", "Gusts 21 kt  \u{00b7}  Bay breeze"),
                        ("BAROMETER", "1018 hPa", "Steady \u{2191}  \u{00b7}  Clear ridge"),
                        ("DEW POINT", "11\u{00b0}C", "58% RH  \u{00b7}  Crisp & dry"),
                        ("SUN & MOON", "07:08 / 16:52", "Waxing Gibbous 78%"),
                    ]
                };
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
                        self.push_hit(mr, HitAction::OpenPreviewDetail(100 + i));
                    }
                }
                py += ((limit.div_ceil(2)) as f64) * (mh + 8.0) + 6.0;
            }
            _ => {
                // World Cities Switcher Page
                if self.rect_visible(py, 20.0) {
                    self.d.label(
                        cx,
                        rect(px, py, pw, 16.0),
                        true,
                        10.0,
                        th.muted,
                        HAlign::Left,
                        if zh { "已收藏城市（点击切换）" } else { "SAVED STATIONS (TAP TO SWITCH ACTIVE CITY)" },
                    );
                }
                py += 22.0;

                let stations = if zh {
                    [
                        ("旧金山", "加州 · 晴朗微风", "19\u{00b0}", 0u32),
                        ("东京", "关东 · 清爽晴空", "17\u{00b0}", 1),
                        ("巴黎", "法兰西岛 · 多云转晴", "15\u{00b0}", 2),
                        ("京都", "关西 · 秋风拂面", "18\u{00b0}", 3),
                        ("苏黎世", "瑞士 · 阿尔卑斯薄雾", "9\u{00b0}", 4),
                        ("雷克雅未克", "冰岛 · 零星阵雨", "6\u{00b0}", 5),
                    ]
                } else {
                    [
                        ("San Francisco", "California, US  \u{00b7}  Bright & Breezy", "19\u{00b0}", 0u32),
                        ("Tokyo", "Kanto, JP  \u{00b7}  Crisp & Clear", "17\u{00b0}", 1),
                        ("Paris", "\u{00ce}le-de-France, FR  \u{00b7}  Partly Sunlit", "15\u{00b0}", 2),
                        ("Kyoto", "Kansai, JP  \u{00b7}  Autumn Breeze", "18\u{00b0}", 3),
                        ("Zurich", "Switzerland  \u{00b7}  Alpine Mist", "9\u{00b0}", 4),
                        ("Reykjavik", "Iceland  \u{00b7}  Passing Showers", "6\u{00b0}", 5),
                    ]
                };
                let active_c = (self.preview_step % 6) as usize;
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
    #[allow(clippy::too_many_arguments)]
    fn draw_parislumiere_page(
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
                // Curated Seine Left Bank Walk Page
                let stops = if zh {
                    [
                        ("01", "新桥 Pont Neuf", "巴黎最古老石桥  \u{00b7}  0.0 公里"),
                        ("02", "塞纳河畔旧书摊", "绿色铁箱画册与古书  \u{00b7}  0.6 公里"),
                        ("03", "塞纳街艺术画廊", "独立版画与胶片摄影  \u{00b7}  1.2 公里"),
                        ("04", "花神咖啡馆露台", "左岸经典晨间浓缩  \u{00b7}  1.8 公里"),
                        ("05", "卢森堡公园喷泉", "美第奇喷泉与绿椅  \u{00b7}  2.5 公里"),
                        ("06", "奥德翁书店与酒馆", "傍晚开胃小酌终点  \u{00b7}  3.2 公里"),
                    ]
                } else {
                    [
                        ("01", "Pont Neuf", "Paris's oldest stone bridge  \u{00b7}  0.0 km"),
                        ("02", "Quai de Conti Bouquinistes", "Green riverside book stalls  \u{00b7}  0.6 km"),
                        ("03", "Rue de Seine Galleries", "Art prints & photography  \u{00b7}  1.2 km"),
                        ("04", "Caf\u{00e9} de Flore Terrace", "Morning espresso stop  \u{00b7}  1.8 km"),
                        ("05", "Jardin du Luxembourg", "Medici Fountain & green chairs  \u{00b7}  2.5 km"),
                        ("06", "Od\u{00e9}on Bookshops & Wine", "Evening aperitif finish  \u{00b7}  3.2 km"),
                    ]
                };
                let done_n = (0..stops.len()).filter(|i| self.is_checked((*i + 4) as u32)).count();
                if self.rect_visible(py, 22.0) {
                    let hdr = if zh {
                        format!("左岸文艺漫步路线  \u{00b7}  已打卡 {done_n}/{} 站", stops.len())
                    } else {
                        format!("LEFT BANK LITERARY WALK  \u{00b7}  {done_n}/{} STOPS", stops.len())
                    };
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
                        self.push_hit(rect(px + 42.0, py, pw - 42.0, h), HitAction::OpenPreviewDetail(100 + i));
                    }
                    py += h + 7.0;
                }
            }
            2 => {
                // Pocket French Phrasebook Page
                let phrases = if zh {
                    [
                        ("咖啡馆", "Un caf\u{00e9} cr\u{00e8}me, s'il vous pla\u{00ee}t.", "请来一杯奶泡咖啡  \u{00b7}  uhn kah-fay krem"),
                        ("餐厅", "L'addition, s'il vous pla\u{00ee}t.", "请结账  \u{00b7}  lah-dee-syohn"),
                        ("烘焙坊", "Un croissant au beurre.", "来一个黄油可颂  \u{00b7}  uhn krwah-sahn"),
                        ("地铁", "O\u{00f9} est la station la plus proche ?", "最近的地铁站在哪里？  \u{00b7}  oo eh lah stah-syohn"),
                        ("礼貌", "C'\u{00e9}tait d\u{00e9}licieux, merci beaucoup.", "非常美味，多谢款待  \u{00b7}  say-tay day-lee-syuh"),
                    ]
                } else {
                    [
                        ("CAF\u{00c9}", "Un caf\u{00e9} cr\u{00e8}me, s'il vous pla\u{00ee}t.", "One coffee with steamed milk  \u{00b7}  uhn kah-fay krem"),
                        ("DINING", "L'addition, s'il vous pla\u{00ee}t.", "The check, please  \u{00b7}  lah-dee-syohn"),
                        ("BAKERY", "Un croissant au beurre.", "One butter croissant  \u{00b7}  uhn krwah-sahn"),
                        ("M\u{00c9}TRO", "O\u{00f9} est la station la plus proche ?", "Where is the nearest Metro?  \u{00b7}  oo eh lah stah-syohn"),
                        ("POLITE", "C'\u{00e9}tait d\u{00e9}licieux, merci beaucoup.", "That was delicious, thank you  \u{00b7}  say-tay day-lee-syuh"),
                    ]
                };
                let limit = if fullscreen { 5 } else { 4 };
                for (i, (cat, fr, en)) in phrases.iter().take(limit).enumerate() {
                    let h = 64.0;
                    if self.rect_visible(py, h) {
                        let bit = (i + 12) as u32;
                        let practiced = self.is_checked(bit);
                        let pr = rect(px, py, pw, h);
                        self.draw_themed_card(cx, pr, th, practiced);
                        self.d.label(cx, rect(px + 12.0, py + 7.0, pw - 74.0, 13.0), true, 9.0, th.accent_a, HAlign::Left, cat);
                        self.d.label(
                            cx,
                            rect(px + pw - 68.0, py + 7.0, 56.0, 13.0),
                            true,
                            9.0,
                            if practiced { th.accent_a } else { th.muted },
                            HAlign::Right,
                            if practiced {
                                if zh { "\u{2713} 已掌握" } else { "\u{2713} Saved" }
                            } else if zh {
                                "点击标记"
                            } else {
                                "Tap pin"
                            },
                        );
                        self.d.label_elided(cx, rect(px + 12.0, py + 22.0, pw - 24.0, 19.0), true, 13.5, th.ink, HAlign::Left, fr);
                        self.d.label_elided(cx, rect(px + 12.0, py + 43.0, pw - 24.0, 14.0), false, 10.0, th.muted, HAlign::Left, en);
                        self.push_hit(pr, HitAction::TogglePreviewCheck(bit));
                    }
                    py += h + 7.0;
                }
            }
            _ => {
                // Saved Favorites & Metro Lines Page
                if self.rect_visible(py, 20.0) {
                    self.d.label(cx, rect(px, py, pw, 16.0), true, 10.0, th.muted, HAlign::Left, if zh { "收藏的巴黎灵感地" } else { "SAVED PARIS FAVORITES" });
                }
                py += 20.0;

                let favs = if zh {
                    [
                        ("孚日广场 Place des Vosges", "玛黑区  \u{00b7}  地铁1号线 Saint-Paul"),
                        ("花神咖啡馆 Caf\u{00e9} de Flore", "圣日耳曼  \u{00b7}  地铁4号线 Od\u{00e9}on"),
                        ("罗丹美术馆雕塑花园", "巴黎七区  \u{00b7}  地铁13号线 Varenne"),
                    ]
                } else {
                    [
                        ("Place des Vosges", "Le Marais  \u{00b7}  M1 Saint-Paul"),
                        ("Caf\u{00e9} de Flore", "St-Germain  \u{00b7}  M4 Od\u{00e9}on"),
                        ("Mus\u{00e9}e Rodin Garden", "7th Arr.  \u{00b7}  M13 Varenne"),
                    ]
                };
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
                    self.d.label(cx, rect(px, py, pw, 16.0), true, 10.0, th.muted, HAlign::Left, if zh { "核心地铁换乘线路" } else { "ESSENTIAL M\u{00c9}TRO LINES" });
                }
                py += 20.0;

                let lines = if zh {
                    [
                        ("M1", "卢浮宫 \u{00b7} 玛黑区 \u{00b7} 香榭丽舍大道", rgb(0xF5, 0x9E, 0x0B)),
                        ("M4", "圣日耳曼 \u{00b7} 奥德翁 \u{00b7} 蒙帕纳斯", rgb(0x93, 0x33, 0xEA)),
                        ("M6", "比尔哈克姆铁塔观景 \u{00b7} 夏乐宫", rgb(0x10, 0xB9, 0x81)),
                    ]
                } else {
                    [
                        ("M1", "Louvre \u{00b7} Marais \u{00b7} Champs-\u{00c9}lys\u{00e9}es", rgb(0xF5, 0x9E, 0x0B)),
                        ("M4", "St-Germain \u{00b7} Od\u{00e9}on \u{00b7} Montparnasse", rgb(0x93, 0x33, 0xEA)),
                        ("M6", "Bir-Hakeim Eiffel View \u{00b7} Trocad\u{00e9}ro", rgb(0x10, 0xB9, 0x81)),
                    ]
                };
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
    #[allow(clippy::too_many_arguments)]
    fn draw_pulsewire_page(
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
                // Daily AI Executive Briefing Page
                let hdr_h = 68.0;
                if self.rect_visible(py, hdr_h) {
                    let hr = rect(px, py, pw, hdr_h);
                    self.draw_themed_card(cx, hr, th, true);
                    self.d.label(cx, rect(px + 12.0, py + 9.0, pw - 24.0, 14.0), true, 9.5, th.accent_a, HAlign::Left, if zh { "第 17 期  \u{00b7}  今日科技晨报" } else { "EDITION #17  \u{00b7}  MORNING SYNTHESIS" });
                    self.d.label_elided(cx, rect(px + 12.0, py + 26.0, pw - 24.0, 20.0), true, 14.5, th.ink, HAlign::Left, if zh { "今日芯片与端侧 AI 三大技术风向" } else { "Three Shifts Moving Silicon & AI Today" });
                    self.d.label(cx, rect(px + 12.0, py + 47.0, pw - 24.0, 14.0), false, 10.0, th.muted, HAlign::Left, if zh { "3 分钟阅读  \u{00b7}  精选自 142 条热门技术讨论" } else { "3 min read  \u{00b7}  Synthesized from 142 top threads" });
                }
                py += hdr_h + 10.0;

                let points = if zh {
                    [
                        ("01  端侧 AI", "4-Bit 推理模型在手机 NPU 突破 120 tok/s", "投机解码草稿头使功耗低于 4W 时吞吐翻倍。"),
                        ("02  RUST 1.97", "并行 Wasm 组件链接提速 38%", "零拷贝组件接口在移动沙盒中全面稳定。"),
                        ("03  移动 GPU", "片上 Tile 共享缓存优于单纯堆算力", "减少离片帧缓冲读写可省电 40%。"),
                    ]
                } else {
                    [
                        ("01  EDGE AI", "4-Bit Reasoning Crosses 120 tok/s on Phone NPUs", "Speculative draft heads double throughput at < 4W."),
                        ("02  RUST 1.97", "Parallel Wasm Component Linking Cuts CI 38%", "Zero-copy canonical ABI stabilizes across host runtimes."),
                        ("03  MOBILE GPU", "Shared Tile Memory Beats Raw FLOPS", "Eliminating off-chip FBO traffic saves 40% frame energy."),
                    ]
                };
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
                let chans = if zh {
                    [
                        ("端侧 AI 与手机 NPU", "今日 42 篇热议", "\u{25b2} +94%", 1u32),
                        ("Rust 与底层系统", "今日 31 篇热议", "\u{25b2} +72%", 2),
                        ("芯片与移动图形", "今日 24 篇热议", "\u{25b2} +68%", 3),
                        ("开源与 Wasm 生态", "今日 58 篇热议", "\u{25b2} +51%", 0),
                        ("具身智能与视觉", "今日 19 篇热议", "\u{25b2} +63%", 1),
                    ]
                } else {
                    [
                        ("Edge AI & NPUs", "42 stories today", "\u{25b2} +94%", 1u32),
                        ("Rust & Systems", "31 stories today", "\u{25b2} +72%", 2),
                        ("Silicon & Mobile GPUs", "24 stories today", "\u{25b2} +68%", 3),
                        ("Open Source & Wasm", "58 stories today", "\u{25b2} +51%", 0),
                        ("Robotics & Vision", "19 stories today", "\u{25b2} +63%", 1),
                    ]
                };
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
                    self.d.label(cx, rect(px, py, pw, 16.0), true, 10.0, th.muted, HAlign::Left, if zh { "离线阅读收藏  \u{00b7}  4 篇（共 14 分钟）" } else { "OFFLINE READING QUEUE  \u{00b7}  4 SAVED (14 MIN)" });
                }
                py += 22.0;

                let saved = if zh {
                    [
                        ("开源推理模型端侧实测突破 120 tok/s", "arxiv.org  \u{00b7}  482 赞  \u{00b7}  4分钟"),
                        ("Rust 1.97 大幅加快 Wasm 组件编译", "rust-lang.org  \u{00b7}  318 赞  \u{00b7}  5分钟"),
                        ("深入解析移动 GPU Tile 内存编译器", "chipsandcheese  \u{00b7}  245 赞  \u{00b7}  6分钟"),
                        ("用 Rust 编写跨平台高性能图形着色器", "makepad.dev  \u{00b7}  198 赞  \u{00b7}  3分钟"),
                    ]
                } else {
                    [
                        ("Open-Weight Reasoning Hits 120 tok/s", "arxiv.org  \u{00b7}  482 pts  \u{00b7}  4m read"),
                        ("Rust 1.97 Speeds Up Wasm Component Builds", "blog.rust-lang.org  \u{00b7}  318 pts  \u{00b7}  5m read"),
                        ("Inside Mobile Tile-Memory GPU Compilers", "chipsandcheese.com  \u{00b7}  245 pts  \u{00b7}  6m read"),
                        ("Writing Portable GLES 3.2 Shaders in Rust", "makepad.dev  \u{00b7}  198 pts  \u{00b7}  3m read"),
                    ]
                };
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
    #[allow(clippy::too_many_arguments)]
    fn draw_habit_page(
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
                let habits = if zh {
                    [
                        ("晨跑 20 分钟", "07:00  \u{00b7}  连胜 14 天"),
                        ("静心阅读 20 页", "08:15  \u{00b7}  连胜 9 天"),
                        ("肩颈拉伸放松", "13:00  \u{00b7}  连胜 6 天"),
                        ("下午无糖自律", "15:00  \u{00b7}  连胜 11 天"),
                        ("晚间感恩日记", "21:30  \u{00b7}  连胜 18 天"),
                    ]
                } else {
                    [
                        ("Morning Run \u{00b7} 20m", "07:00  \u{00b7}  14d streak"),
                        ("Read 20 Pages", "08:15  \u{00b7}  9d streak"),
                        ("Deep Mobility Stretch", "13:00  \u{00b7}  6d streak"),
                        ("Zero Sugar Afternoon", "15:00  \u{00b7}  11d streak"),
                        ("Evening Gratitude Log", "21:30  \u{00b7}  18d streak"),
                    ]
                };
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
                    self.d.label(cx, rect(px + 10.0, py + 8.0, hw - 20.0, 14.0), true, 9.5, th.muted, HAlign::Left, if zh { "当前连胜" } else { "CURRENT STREAK" });
                    self.d.label(cx, rect(px + 10.0, py + 26.0, hw - 20.0, 26.0), true, 22.0, th.accent_a, HAlign::Left, if zh { "14 天" } else { "14 Days" });
                    self.push_hit(c1, HitAction::OpenPreviewDetail(0));
                    let c2 = rect(px + hw + 8.0, py, hw, 72.0);
                    self.draw_themed_card(cx, c2, th, false);
                    self.d.label(cx, rect(c2.pos.x + 10.0, py + 8.0, hw - 20.0, 14.0), true, 9.5, th.muted, HAlign::Left, if zh { "30天完成率" } else { "30D CONSISTENCY" });
                    self.d.label(cx, rect(c2.pos.x + 10.0, py + 26.0, hw - 20.0, 26.0), true, 22.0, th.ink, HAlign::Left, "92%");
                    self.push_hit(c2, HitAction::OpenPreviewDetail(1));
                }
                py += 82.0;
                let ch = rect(px, py, pw, 118.0);
                self.draw_themed_card(cx, ch, th, false);
                self.d.label(cx, rect(px + 12.0, py + 10.0, pw - 24.0, 15.0), true, 10.0, th.muted, HAlign::Left, if zh { "本周完成柱状图" } else { "WEEKLY COMPLETION BARS" });
                let bars = [("Mon", 0.85), ("Tue", 1.0), ("Wed", 0.80), ("Thu", 1.0), ("Fri", 0.90), ("Sat", 1.0), ("Sun", 0.95)];
                let bw = (pw - 24.0) / 7.0;
                for (i, (d, f)) in bars.iter().enumerate() {
                    let bx = px + 12.0 + (i as f64) * bw;
                    let bh = 12.0 + *f * 50.0;
                    self.d.rounded(cx, rect(bx + (bw - 14.0) * 0.5, py + 94.0 - bh, 14.0, bh), 4.0, th.accent_a);
                    self.d.label(cx, rect(bx, py + 98.0, bw, 14.0), true, 9.5, th.muted, HAlign::Center, d);
                }
                self.push_hit(ch, HitAction::OpenPreviewDetail(2));
                py += 126.0;
            }
            _ => {
                let notes = if zh {
                    [
                        ("12月5日  \u{00b7}  5/5 已完成", "晨跑配速创本月最佳（5:12/km）。"),
                        ("12月4日  \u{00b7}  4/5 已完成", "上班前读完第6章，早睡精神极佳。"),
                        ("12月3日  \u{00b7}  5/5 已完成", "午间15分钟拉伸后下午完全不困。"),
                    ]
                } else {
                    [
                        ("Dec 5  \u{00b7}  5/5 Done", "Best morning run pace this month (5:12/km)."),
                        ("Dec 4  \u{00b7}  4/5 Done", "Finished chapter 6 before work, slept early."),
                        ("Dec 3  \u{00b7}  5/5 Done", "Zero afternoon slump after 15m mobility stretch."),
                    ]
                };
                let limit = if fullscreen { 3 } else { 2 };
                for (i, (d, body)) in notes.iter().take(limit).enumerate() {
                    let nr = rect(px, py, pw, 64.0);
                    self.draw_themed_card(cx, nr, th, false);
                    self.d.label(cx, rect(px + 12.0, py + 8.0, pw - 24.0, 15.0), true, 10.5, th.accent_a, HAlign::Left, d);
                    self.d.label_elided(cx, rect(px + 12.0, py + 28.0, pw - 24.0, 22.0), true, 12.5, th.ink, HAlign::Left, body);
                    self.push_hit(nr, HitAction::OpenPreviewDetail(i));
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
                let cur = if zh { "\u{00a5}" } else { "$" };
                let mut rows: Vec<(String, String, String)> = self
                    .preview_ledger_entries
                    .iter()
                    .map(|(l_en, l_zh, cat_en, cat_zh, amt)| {
                        let m = if zh { l_zh.to_string() } else { l_en.to_string() };
                        let meta = if zh {
                            format!("{cat_zh}  \u{00b7}  刚刚")
                        } else {
                            format!("{cat_en}  \u{00b7}  Just now")
                        };
                        (m, meta, format!("-{cur}{amt}.00"))
                    })
                    .collect();
                let defaults = if zh {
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
                for (m, meta, a) in defaults {
                    rows.push((m.to_string(), meta.to_string(), a.to_string()));
                }
                let limit = if fullscreen { 6 } else { 4 };
                for (i, (merchant, meta, amt)) in rows.iter().take(limit).enumerate() {
                    let h = 50.0;
                    if self.rect_visible(py, h) {
                        let tr = rect(px, py, pw, h);
                        self.draw_themed_card(cx, tr, th, i < self.preview_ledger_entries.len());
                        self.d.label_elided(cx, rect(px + 12.0, py + 8.0, pw - 86.0, 18.0), true, 12.5, th.ink, HAlign::Left, merchant);
                        self.d.label_elided(cx, rect(px + 12.0, py + 28.0, pw - 86.0, 14.0), false, 10.0, th.muted, HAlign::Left, meta);
                        self.d.label(cx, rect(px + pw - 74.0, py + 15.0, 62.0, 18.0), true, 12.5, th.accent_a, HAlign::Right, amt);
                        self.push_hit(tr, HitAction::OpenPreviewDetail(i));
                    }
                    py += h + 6.0;
                }
            }
            2 => {
                let dining_used = 168 + self.preview_ledger_dining;
                let transit_used = 76 + self.preview_ledger_transit;
                let cur = if zh { "\u{00a5}" } else { "$" };
                let cats = [
                    (if zh { "生鲜买菜" } else { "Groceries" }, format!("{cur}284 / {cur}450"), 0.63),
                    (if zh { "餐饮与咖啡" } else { "Dining & Coffee" }, format!("{cur}{dining_used} / {cur}320"), (dining_used as f64 / 320.0).min(1.0)),
                    (if zh { "交通出行" } else { "Transit & Fuel" }, format!("{cur}{transit_used} / {cur}180"), (transit_used as f64 / 180.0).min(1.0)),
                    (if zh { "数码与云服务" } else { "Tech & Cloud" }, format!("{cur}112 / {cur}200"), 0.56),
                ];
                let limit = if fullscreen { 4 } else { 3 };
                for (i, (name, val, frac)) in cats.iter().take(limit).enumerate() {
                    let h = 58.0;
                    if self.rect_visible(py, h) {
                        let cr = rect(px, py, pw, h);
                        self.draw_themed_card(cx, cr, th, false);
                        self.d.label(cx, rect(px + 12.0, py + 10.0, pw - 110.0, 18.0), true, 12.5, th.ink, HAlign::Left, name);
                        self.d.label(cx, rect(px + pw - 104.0, py + 10.0, 92.0, 18.0), true, 11.5, th.accent_a, HAlign::Right, val);
                        self.d.rounded(cx, rect(px + 12.0, py + 36.0, pw - 24.0, 9.0), 4.5, th.canvas);
                        self.d.rounded(cx, rect(px + 12.0, py + 36.0, (pw - 24.0) * *frac, 9.0), 4.5, th.accent_a);
                        self.push_hit(cr, HitAction::OpenPreviewDetail(i));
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
                self.push_hit(cr, HitAction::OpenPreviewDetail(0));
                py += 104.0;

                let bills = if zh {
                    [("光纤宽带  \u{00b7}  12月10日", "\u{00a5}65.00"), ("云盘与 GitHub  \u{00b7}  12月14日", "\u{00a5}14.99")]
                } else {
                    [("Fiber Internet  \u{00b7}  Dec 10", "$65.00"), ("iCloud + GitHub  \u{00b7}  Dec 14", "$14.99")]
                };
                for (i, (b, v)) in bills.iter().enumerate() {
                    let br = rect(px, py, pw, 44.0);
                    self.draw_themed_card(cx, br, th, false);
                    self.d.label_elided(cx, rect(px + 12.0, py + 12.0, pw - 86.0, 18.0), true, 12.0, th.ink, HAlign::Left, b);
                    self.d.label(cx, rect(px + pw - 74.0, py + 12.0, 62.0, 18.0), true, 12.0, th.muted, HAlign::Right, v);
                    self.push_hit(br, HitAction::OpenPreviewDetail(i + 1));
                    py += 50.0;
                }
            }
        }
        py + 12.0
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_focus_page(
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
                let tasks = if zh {
                    [
                        ("打磨多页应用交互体验", "已完成 2/3 轮  \u{00b7}  50 分钟"),
                        ("优化 120Hz 顺滑帧率体验", "1 轮专注  \u{00b7}  25 分钟"),
                        ("撰写新版本更新说明", "1 轮专注  \u{00b7}  25 分钟"),
                        ("完成上线前安全自检", "已完成  \u{00b7}  15 分钟"),
                    ]
                } else {
                    [
                        ("Ship Multi-Page App Templates", "2/3 blocks  \u{00b7}  50 min"),
                        ("Profile 120Hz GPU Frame Pacing", "1 block  \u{00b7}  25 min"),
                        ("Draft Release Notes & Changelog", "1 block  \u{00b7}  25 min"),
                        ("Verify Offline Readiness Gate", "Done  \u{00b7}  15 min"),
                    ]
                };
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
                self.d.label(cx, rect(px + 12.0, py + 10.0, pw - 24.0, 14.0), true, 10.0, th.accent_a, HAlign::Left, if zh { "今日深度专注" } else { "DEEP WORK TODAY" });
                self.d.label(cx, rect(px + 12.0, py + 28.0, pw - 24.0, 28.0), true, 24.0, th.ink, HAlign::Left, if zh { "2小时15分  \u{00b7}  5 轮" } else { "2h 15m  \u{00b7}  5 Blocks" });
                self.d.label(cx, rect(px + 12.0, py + 60.0, pw - 24.0, 15.0), false, 10.5, th.muted, HAlign::Left, if zh { "黄金心流时段：09:30 \u{2013} 11:45" } else { "Peak flow window: 09:30 \u{2013} 11:45 AM" });
                self.push_hit(cr, HitAction::OpenPreviewDetail(0));
                py += 96.0;

                let wk = rect(px, py, pw, 108.0);
                self.draw_themed_card(cx, wk, th, false);
                self.d.label(cx, rect(px + 12.0, py + 8.0, pw - 24.0, 14.0), true, 9.5, th.muted, HAlign::Left, if zh { "7日专注时长（共 16.4 小时）" } else { "7-DAY FOCUS HOURS (16.4H TOTAL)" });
                let hrs = [("M", 0.7), ("T", 0.9), ("W", 0.65), ("T", 1.0), ("F", 0.8), ("S", 0.45), ("S", 0.6)];
                let bw = (pw - 24.0) / 7.0;
                for (i, (d, f)) in hrs.iter().enumerate() {
                    let bx = px + 12.0 + (i as f64) * bw;
                    let bh = 10.0 + *f * 46.0;
                    self.d.rounded(cx, rect(bx + (bw - 14.0) * 0.5, py + 84.0 - bh, 14.0, bh), 4.0, th.accent_a);
                    self.d.label(cx, rect(bx, py + 88.0, bw, 14.0), true, 9.5, th.muted, HAlign::Center, d);
                }
                self.push_hit(wk, HitAction::OpenPreviewDetail(1));
                py += 116.0;
            }
            _ => {
                let envs = if zh {
                    [
                        ("工作室窗外细雨", "轻柔中频雨点敲窗声"),
                        ("温暖布朗白噪音", "隔绝咖啡馆与环境人声"),
                        ("东京黑胶 Lo-Fi 轻音乐", "80 BPM 舒缓键盘律动"),
                    ]
                } else {
                    [
                        ("Rain on Studio Glass", "Soft mid-frequency rain patter"),
                        ("Warm Brown Noise", "Blocks office & cafe chatter"),
                        ("Tokyo Vinyl Lo-Fi", "80 BPM instrumental dust & keys"),
                    ]
                };
                for (i, (name, sub)) in envs.iter().enumerate() {
                    let bit = (i + 20) as u32;
                    let on = self.is_checked(bit);
                    let er = rect(px, py, pw, 56.0);
                    self.draw_themed_card(cx, er, th, on);
                    self.d.label_elided(cx, rect(px + 12.0, py + 9.0, pw - 74.0, 18.0), true, 13.0, th.ink, HAlign::Left, name);
                    self.d.label_elided(cx, rect(px + 12.0, py + 30.0, pw - 74.0, 15.0), false, 10.0, th.muted, HAlign::Left, sub);
                    let pill = rect(px + pw - 58.0, py + 17.0, 46.0, 22.0);
                    self.draw_themed_pill(cx, pill, th, on, if on { if zh { "播放中" } else { "PLAY" } } else if zh { "关闭" } else { "OFF" }, 9.5);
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
        _project: &StudioProject,
        archetype: &str,
        th: &PreviewTheme,
        detail_idx: usize,
        px: f64,
        mut py: f64,
        pw: f64,
        fullscreen: bool,
        zh: bool,
    ) -> f64 {
        let is_template_preview = matches!(self.screen, Screen::TemplatePreview { .. });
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
        let bit = ((detail_idx % 8) + 24) as u32;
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
            "wanderatlas" if zh => match detail_idx {
                200 => (
                    "电子登机牌  \u{00b7}  ANA NH007",
                    "旧金山 SFO \u{2192} 关西 KIX",
                    "G9 登机口  \u{00b7}  座位 14A（靠窗）",
                    "登机时间 11:25",
                    "状态：准点起飞",
                    "国际航站楼 G 区安检后左转步行 4 分钟即达 G9 登机口。",
                    "含 2 件托运行李额度与靠窗餐食预约，离线二维码已缓存至本机。",
                    "抵达关西机场后可直接在 JR 绿色窗口兑换关西周游卡。",
                ),
                201 => (
                    "旅馆预订确认  \u{00b7}  #KY-8842",
                    "虹夕诺雅 京都岚山",
                    "岚山桂川河畔  \u{00b7}  15:00 入住",
                    "专属木船接驳码头",
                    "已含早晚餐怀石",
                    "请于 15:00 前 10 分钟抵达渡月桥南侧专属码头乘坐摇橹船入园。",
                    "包含晚间 20:30 桧木风吕预约与清晨古寺晨钟冥想体验。",
                    "离线路线、门禁密码与前台电话已加密保存在本机，无网亦可查看。",
                ),
                202 => (
                    "晚餐预约  \u{00b7}  19:30",
                    "先斗町割烹怀石料理",
                    "京都先斗町通  \u{00b7}  2 位客人",
                    "吧台 4-5 号席位",
                    "秋季 7 道式会席",
                    "当季松茸清汤、备长炭烤香鱼与宇治抹茶和果子。",
                    "从四条河原町站 1A 出口沿灯笼小巷向北步行 6 分钟即可抵达。",
                    "点击右上角收藏，可将此预约卡片置顶至行程总览页。",
                ),
                110..=114 => match detail_idx - 110 {
                    1 => (
                        "阿马尔菲第 1 天  \u{00b7}  12:30",
                        "拉韦洛柠檬露台午餐",
                        "意大利阿马尔菲山城  \u{00b7}  悬崖海景露台",
                        "招牌：手工柠檬意面",
                        "已预约靠栏杆位",
                        "坐拥第勒尼安海 180 度全景，推荐尝试现刨阿马尔菲柠檬皮意面。",
                        "午后可顺道步行 6 分钟前往鲁菲洛别墅花园欣赏海岸双穹顶。",
                        "下一站：辛布隆别墅无穷露台（步行 10 分钟）。",
                    ),
                    2 => (
                        "阿马尔菲第 1 天  \u{00b7}  15:30",
                        "辛布隆别墅花园",
                        "拉韦洛高地  \u{00b7}  无穷露台",
                        "开放至 19:00",
                        "门票：\u{20ac}10",
                        "穿过玫瑰长廊直达悬崖尽头的古典石像露台，视野绝佳。",
                        "下午四点阳光柔和，最适合拍摄地中海海天一色全景。",
                        "游览结束后可乘巴士或沿阶梯下行返回阿马尔菲码头。",
                    ),
                    3 => (
                        "阿马尔菲第 1 天  \u{00b7}  18:15",
                        "波西塔诺日落渡船",
                        "阿马尔菲码头 \u{2192} 波西塔诺海滩",
                        "航程 25 分钟",
                        "建议坐右侧甲板",
                        "从海面仰望层层叠叠的彩色悬崖小屋，避开盘山公路拥堵。",
                        "日落时分海风微凉，建议备一件轻薄针织外套。",
                        "抵达码头后步行 3 分钟即可到达海滨餐厅。",
                    ),
                    4 => (
                        "阿马尔菲第 1 天  \u{00b7}  20:00",
                        "海滨炭烤海鲜晚餐",
                        "波西塔诺海滩  \u{00b7}  2 位海景席",
                        "当日现捕海鲈鱼",
                        "当地白葡萄酒搭配",
                        "现烤地中海鲜鱼配柠檬橄榄油，佐冰镇坎帕尼亚白葡萄酒。",
                        "餐后可沿灯火点点的沙滩步道慢行返回酒店。",
                        "所有预约信息均已离线保存，海湾信号弱也不影响出示。",
                    ),
                    _ => (
                        "阿马尔菲第 1 天  \u{00b7}  08:15",
                        "众神之路悬崖徒步",
                        "博梅拉诺 \u{2192} 诺切莱  \u{00b7}  约 7.8 公里",
                        "建议徒步 3 小时",
                        "难度：中等轻徒步",
                        "清晨从博梅拉诺广场出发，全程顺坡俯瞰波西塔诺与卡普里岛。",
                        "沿途有山泉补水点，建议穿防滑运动鞋并携带 1L 饮用水。",
                        "抵达诺切莱后可品尝山崖现榨柠檬冰沙并乘接驳车下山。",
                    ),
                },
                120..=124 => match detail_idx - 120 {
                    1 => (
                        "冰岛第 3 天  \u{00b7}  11:45",
                        "维克镇黑沙滩烘焙屋",
                        "冰岛南部一号公路  \u{00b7}  维克镇中心",
                        "暖心羊肉浓汤",
                        "现烤火山黑麦面包",
                        "结束早间瀑布徒步后在这里喝一碗热腾腾的冰岛传统羊肉汤。",
                        "店外即可远眺雷尼斯德兰格海蚀柱与大西洋白浪。",
                        "下一站：沿 1 号公路向东驾车前往杰古沙龙冰河湖。",
                    ),
                    2 => (
                        "冰岛第 3 天  \u{00b7}  14:30",
                        "杰古沙龙冰河湖",
                        "瓦特纳冰川南缘  \u{00b7}  蓝色浮冰泻湖",
                        "气温约 2\u{00b0}C",
                        "偶遇野生海豹群",
                        "千年冰川崩落形成的深蓝浮冰静静漂向大西洋入海口。",
                        "沿湖岸西侧步道人少景阔，适合拍摄冰川倒影。",
                        "步行穿过公路桥 5 分钟即达钻石沙滩。",
                    ),
                    3 => (
                        "冰岛第 3 天  \u{00b7}  17:00",
                        "钻石沙滩日落漫步",
                        "布雷扎梅尔库尔黑沙滩  \u{00b7}  黄金时刻",
                        "海浪冲刷晶莹冰块",
                        "注意防滑与海浪",
                        "夕阳将散落在玄武岩黑沙上的透明冰块映照得如钻石般璀璨。",
                        "拍摄低机位特写时请注意观察涌浪，切勿背对大海。",
                        "日落后返回营地整备三脚架，准备晚间极光观测。",
                    ),
                    4 => (
                        "冰岛第 3 天  \u{00b7}  22:30",
                        "极光观测高地",
                        "一号公路无光害观景台  \u{00b7}  KP-5 活跃",
                        "晴空率 88%",
                        "建议曝光 6–10 秒",
                        "当前地磁指数达 KP-5，北方地平线上方极光带清晰可见。",
                        "请携带防风羽绒服、热饮保温杯与三脚架，避免车灯直射。",
                        "离线地图已标注返回酒店的安全会车点。",
                    ),
                    _ => (
                        "冰岛第 3 天  \u{00b7}  08:30",
                        "斯科加瀑布上方步道",
                        "冰岛南岸  \u{00b7}  60 米高巨幅瀑布",
                        "527 级观景台阶",
                        "峡谷 20 座瀑布群",
                        "登上瀑布顶端继续沿河流向内陆徒步 2 公里，一路穿过峡谷瀑布。",
                        "靠近水雾区地面湿滑，建议穿防水冲锋衣与防水徒步鞋。",
                        "下一站：维克镇黑沙滩烘焙屋热午餐。",
                    ),
                },
                101 => (
                    "京都第 2 天  \u{00b7}  10:30",
                    "天龙寺曹源池庭园",
                    "京都岚山  \u{00b7}  世界文化遗产",
                    "门票：\u{00a5}500",
                    "建议游览 60 分钟",
                    "借景岚山与龟山的回游式池泉庭园，四季红叶与青松相映成趣。",
                    "推荐脱鞋进入大方丈木质回廊静坐，俯瞰曹源池全貌。",
                    "由北门出园即无缝衔接竹林小径。",
                ),
                102 => (
                    "京都第 2 天  \u{00b7}  13:15",
                    "锦市场地道美食巡礼",
                    "京都市中心  \u{00b7}  四百米百年拱廊",
                    "京都厨房",
                    "建议备少量现金",
                    "推荐现烤宇治抹茶团子、京风玉子烧与鲜豆皮刺身。",
                    "礼仪提示：请站在摊位指定区域内享用食物，切勿边走边吃。",
                    "步行 12 分钟可前往鸭川沿岸散步消食。",
                ),
                103 => (
                    "京都第 2 天  \u{00b7}  16:45",
                    "清水寺悬空舞台日落",
                    "京都东山区  \u{00b7}  国宝级木构舞台",
                    "日落视野绝佳",
                    "沿二年坂三年坂上行",
                    "139 根巨木榫卯架起的清水舞台在晚霞中俯瞰整座京都盆地。",
                    "下山时经过石塀小路，傍晚灯光亮起格外静谧雅致。",
                    "下一站：19:30 先斗町割烹怀石晚餐。",
                ),
                104 => (
                    "京都第 2 天  \u{00b7}  19:30",
                    "先斗町割烹怀石料理",
                    "京都先斗町通  \u{00b7}  2 位客人",
                    "吧台 4-5 号席位",
                    "秋季 7 道式会席",
                    "当季松茸清汤、备长炭烤香鱼与宇治抹茶和果子。",
                    "从四条河原町站 1A 出口沿灯笼小巷向北步行 6 分钟即可抵达。",
                    "点击右上角收藏，可将此预约卡片置顶至行程总览页。",
                ),
                _ => (
                    "行程景点  \u{00b7}  07:30",
                    "岚山竹林小径",
                    "京都右京区  \u{00b7}  JR 嵯峨野线 22 分钟",
                    "最佳光线 07:30\u{2013}08:30",
                    "免费开放  \u{00b7}  漫步 45 分钟",
                    "推荐由天龙寺北门进入，在清晨人潮到来前独享静谧高耸的翠竹走廊。",
                    "向南步行可前往大河内山庄茶室，俯瞰桂川峡谷红叶与远山。",
                    "下一站：天龙寺枯山水庭园（步行 4 分钟）。已备好交通西瓜卡。",
                ),
            },
            "wanderatlas" => match detail_idx {
                200 => (
                    "BOARDING PASS  \u{00b7}  ANA NH007",
                    "San Francisco SFO \u{2192} Osaka KIX",
                    "Gate G9  \u{00b7}  Seat 14A (Window)",
                    "Boarding 11:25 AM",
                    "Status: On Time",
                    "Proceed through International Terminal G security and turn left — 4-minute walk to Gate G9.",
                    "Includes 2 checked bags and Japanese meal selection; offline barcode cached locally.",
                    "Exchange your JR Kansai Pass at the green JR ticket office upon landing at KIX.",
                ),
                201 => (
                    "RYOKAN RESERVATION  \u{00b7}  CONF #KY-8842",
                    "Hoshinoya Kyoto Riverside",
                    "Arashiyama Katsura River  \u{00b7}  Check-in 15:00",
                    "Private Wooden Boat Pier",
                    "Paid \u{00b7} Breakfast + Kaiseki",
                    "Arrive at Togetsukyo South Pier 10 minutes before your 15:00 river boat transfer.",
                    "Includes evening cedar-bath reservation at 20:30 and morning temple bell meditation.",
                    "Offline directions, Wi-Fi code, and concierge phone are saved locally for zero-roaming access.",
                ),
                202 => (
                    "DINING RESERVATION  \u{00b7}  19:30",
                    "Pontocho Kappo Kaiseki",
                    "Pontocho-dori Lane, Kyoto  \u{00b7}  2 Guests",
                    "Counter Seats 4 & 5",
                    "7-Course Autumn Menu",
                    "Seasonal matsutake broth, charcoal-seared sweetfish, and Uji matcha wagashi.",
                    "Walk 6 minutes north from Shijo-Kawaramachi Station Exit 1A along the lantern-lit alley.",
                    "Tap Save above to pin this booking card to your offline Trip Overview.",
                ),
                110..=114 => match detail_idx - 110 {
                    1 => (
                        "AMALFI DAY 1  \u{00b7}  12:30",
                        "Ravello Lemon Terrace",
                        "Ravello Cliffside  \u{00b7}  Tyrrhenian Sea View",
                        "Specialty: Scialatielli",
                        "Terrace Table Held",
                        "Panoramic sea-terrace lunch featuring handmade pasta tossed with fresh Amalfi lemon zest.",
                        "Stroll 6 minutes afterward to Villa Rufolo's cliffside gardens.",
                        "Next stop: Villa Cimbrone Terrace of Infinity (10 min walk).",
                    ),
                    2 => (
                        "AMALFI DAY 1  \u{00b7}  15:30",
                        "Villa Cimbrone Gardens",
                        "Ravello Ridge  \u{00b7}  Terrace of Infinity",
                        "Open until 19:00",
                        "Entry: \u{20ac}10",
                        "Walk the cypress avenue to the marble-bust balcony suspended high over the Mediterranean.",
                        "Late-afternoon sun casts warm golden light across the coast below.",
                        "Descend via coastal bus or scenic stone stairs back to Amalfi harbor.",
                    ),
                    3 => (
                        "AMALFI DAY 1  \u{00b7}  18:15",
                        "Positano Spiaggia Ferry",
                        "Amalfi Pier \u{2192} Positano Marina",
                        "25 min coastal ride",
                        "Sit on starboard deck",
                        "Watch pastel cliffside villages glow at sunset from the water with zero road traffic.",
                        "Bring a light sweater for the sea breeze as dusk settles.",
                        "Waterfront dining is a 3-minute walk from Positano pier.",
                    ),
                    4 => (
                        "AMALFI DAY 1  \u{00b7}  20:00",
                        "Da Adolfo Waterfront",
                        "Positano Cove  \u{00b7}  Table for 2",
                        "Catch of the Day",
                        "Crisp Campania White",
                        "Wood-grilled Mediterranean sea bass with lemon-leaf olive oil right beside the surf.",
                        "Enjoy a quiet moonlit walk along the pebble cove back to your hotel.",
                        "Reservation details stay cached offline even in low-signal coastal coves.",
                    ),
                    _ => (
                        "AMALFI DAY 1  \u{00b7}  08:15",
                        "Path of the Gods Ridge",
                        "Bomerano \u{2192} Nocelle  \u{00b7}  7.8 km cliff trail",
                        "Allow 3 hours",
                        "Moderate Ridge Walk",
                        "Start early from Bomerano piazza for a gentle downhill ridge traverse toward Capri.",
                        "Wear grippy trail shoes and carry 1L water; spring fountains sit halfway along the route.",
                        "Reward yourself with fresh lemon granita in Nocelle before riding down to Positano.",
                    ),
                },
                120..=124 => match detail_idx - 120 {
                    1 => (
                        "ICELAND DAY 3  \u{00b7}  11:45",
                        "Vik Black Sand Bakery",
                        "Ring Road South  \u{00b7}  Vik Village",
                        "Lamb Soup & Rye",
                        "Warm Volcanic Loaf",
                        "Refuel after your morning waterfall hike with steaming Icelandic lamb soup and dark rye.",
                        "Views of the Reynisdrangar basalt sea stacks sit just two blocks south.",
                        "Next stop: Drive east on Route 1 toward Jokulsarlon Glacier Lagoon.",
                    ),
                    2 => (
                        "ICELAND DAY 3  \u{00b7}  14:30",
                        "Jokulsarlon Lagoon",
                        "Vatnajokull Edge  \u{00b7}  Glacial Icebergs",
                        "Temp: ~2\u{00b0}C",
                        "Wild Seal Spotting",
                        "Millennia-old electric-blue icebergs drift silently toward the North Atlantic channel.",
                        "Follow the quieter west shore path for unobstructed glacier reflections.",
                        "Diamond Beach sits just a 5-minute walk across the highway bridge.",
                    ),
                    3 => (
                        "ICELAND DAY 3  \u{00b7}  17:00",
                        "Diamond Beach Walk",
                        "Breidamerkursandur  \u{00b7}  Golden Hour",
                        "Crystal Ice Shards",
                        "Watch Sneaker Waves",
                        "Low sunset light ignites sculpted glacier ice resting on jet-black volcanic sand.",
                        "Keep an eye on incoming Atlantic swells when framing low-angle photos.",
                        "Head back to basecamp after dusk to prep tripods for tonight's aurora watch.",
                    ),
                    4 => (
                        "ICELAND DAY 3  \u{00b7}  22:30",
                        "Aurora Lookout Ridge",
                        "Dark-Sky Turnout  \u{00b7}  KP-5 Forecast",
                        "Clear Skies 88%",
                        "6–10s Exposure",
                        "Strong geomagnetic KP-5 activity paints emerald ribbons directly over the northern ridge.",
                        "Pack windproof down layers, hot thermos tea, and a sturdy tripod.",
                        "Offline GPS waypoints mark safe pull-off bays along Route 1.",
                    ),
                    _ => (
                        "ICELAND DAY 3  \u{00b7}  08:30",
                        "Skogafoss Upper Trail",
                        "South Coast  \u{00b7}  60m Cascade",
                        "527 Stair Climb",
                        "20 Canyon Falls",
                        "Climb past the main mist curtain and hike 2 km upriver past twenty hidden canyon waterfalls.",
                        "Waterproof shell and boots strongly recommended near the spray zone.",
                        "Next stop: Hot soup and rye bread in Vik village.",
                    ),
                },
                101 => (
                    "KYOTO DAY 2  \u{00b7}  10:30",
                    "Tenryu-ji Zen Garden",
                    "Arashiyama, Kyoto  \u{00b7}  UNESCO World Heritage",
                    "Entry: \u{00a5}500",
                    "Allow 60 min",
                    "14th-century Sogenchi pond garden borrowing Arashiyama's forested ridge as its backdrop.",
                    "Sit along the wide cedar veranda of the Hojo Hall for a peaceful garden panorama.",
                    "Exit through the North Gate right into the Bamboo Grove.",
                ),
                102 => (
                    "KYOTO DAY 2  \u{00b7}  13:15",
                    "Nishiki Market Tasting",
                    "Central Kyoto  \u{00b7}  5-Block Covered Arcade",
                    "Kyoto's Kitchen",
                    "Carry Small Yen",
                    "Sample freshly grilled matcha dango, rolled dashi omelet, and chilled yuba sashimi.",
                    "Local etiquette: enjoy bites right beside the stall rather than walking while eating.",
                    "Stroll 12 minutes east to the Kamo River embankment afterward.",
                ),
                103 => (
                    "KYOTO DAY 2  \u{00b7}  16:45",
                    "Kiyomizu-dera Dusk",
                    "Higashiyama, Kyoto  \u{00b7}  Wooden Stage",
                    "Prime Sunset View",
                    "Approach via Ninenzaka",
                    "139 interlocking timber pillars frame a sweeping amber vista over Kyoto's rooftops.",
                    "Descend through lantern-lit Ishibei-koji lane as twilight settles.",
                    "Next stop: 19:30 Pontocho Alley Kaiseki dinner.",
                ),
                104 => (
                    "KYOTO DAY 2  \u{00b7}  19:30",
                    "Pontocho Alley Kaiseki",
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
            "auraflow" if zh => match detail_idx {
                200 => (
                    "恢复指数  \u{00b7}  92/100",
                    "今日身心恢复极佳",
                    "HRV 68 ms  \u{00b7}  静息心率 54 bpm  \u{00b7}  睡眠 7小时48分",
                    "较上周 +9 ms",
                    "深睡与 REM 占 91%",
                    "昨晚深度睡眠充足，交感与副交感神经处于理想平衡状态。",
                    "今日非常适合安排高专注度创意工作，午后保持稳定补水即可。",
                    "所有健康数据均 100% 存储在设备本地沙盒，无云端上传。",
                ),
                201 => (
                    "引导呼吸练习  \u{00b7}  5 分钟",
                    "4-7-8 晚间神经放松",
                    "吸气 4 秒  \u{00b7}  屏息 7 秒  \u{00b7}  缓呼 8 秒",
                    "目标：降低心率",
                    "建议 4 组循环",
                    "通过延长呼气时间激活副交感神经，可在 3 分钟内有效舒缓紧绷感。",
                    "可切换到下方「呼吸」标签页，搭配雨声或海浪白噪音跟练。",
                    "坚持睡前练习 7 天，夜间静息心率平均可降低 2–4 bpm。",
                ),
                1 => (
                    "身心随笔  \u{00b7}  12月4日",
                    "内心平静  \u{00b7}  静息心率 53 bpm",
                    "睡前 4-7-8 呼吸练习后深度入眠",
                    "心情：平静放松",
                    "饮水完成率 100%",
                    "睡前放下手机做了 5 分钟 4-7-8 呼吸，入睡速度明显加快。",
                    "次日清晨醒来精力恢复度达到本周峰值，全天情绪平稳。",
                    "点击左上角返回可继续浏览其余身心记录。",
                ),
                2 => (
                    "身心随笔  \u{00b7}  12月3日",
                    "节奏平稳  \u{00b7}  14:00 后无咖啡因",
                    "午后改喝热抹茶与温水，晚间阅读高效轻松",
                    "心情：专注平和",
                    "习惯打卡 5/5",
                    "严格在下午 2 点后停止摄入咖啡因，夜间翻身次数显著减少。",
                    "晚间在无屏幕环境下安静阅读 30 页，睡眠质量提升明显。",
                    "点击右上角收藏可标记为本周最佳作息范本。",
                ),
                _ => (
                    "身心随笔  \u{00b7}  12月5日",
                    "精力充沛  \u{00b7}  晨间阳光散步",
                    "17:00 前完成 2,250 ml 饮水目标",
                    "心情：充沛明朗",
                    "连续打卡 14 天",
                    "清晨户外阳光散步 20 分钟迅速驱散困意，上午专注度极高。",
                    "全天按节奏补水并完成肩颈拉伸，下午完全没有疲惫感。",
                    "所有记录均安全保存在本地，可随时离线翻阅复盘。",
                ),
            },
            "auraflow" => match detail_idx {
                200 => (
                    "READINESS SCORE  \u{00b7}  92/100",
                    "Optimal Recovery Window",
                    "HRV 68 ms  \u{00b7}  Resting HR 54 bpm  \u{00b7}  Sleep 7h 48m",
                    "+9 ms vs Last Week",
                    "91% Deep + REM",
                    "Overnight autonomic balance recovered cleanly with strong deep-sleep architecture.",
                    "Great day for deep creative focus — maintain steady hydration through late afternoon.",
                    "All wellness records stay 100% private in your local device sandbox.",
                ),
                201 => (
                    "GUIDED BREATH SESSION  \u{00b7}  5 MIN",
                    "4-7-8 Evening Nervous System Reset",
                    "Inhale 4s  \u{00b7}  Hold 7s  \u{00b7}  Slow Exhale 8s",
                    "Parasympathetic Calm",
                    "4 Full Cycles",
                    "Lengthening each exhale activates vagal tone and lowers stress within minutes.",
                    "Switch to the Breathe tab below to follow the live concentric pacer with ambient rain.",
                    "Practicing 4-7-8 before bed consistently trims overnight resting HR by 2–4 bpm.",
                ),
                1 => (
                    "JOURNAL ENTRY  \u{00b7}  DEC 4",
                    "Calm  \u{00b7}  Resting HR 53 bpm",
                    "4-7-8 breathing before bed deepened overnight recovery",
                    "Mood: Calm",
                    "Hydration: 100%",
                    "Five minutes of 4-7-8 breathwork screen-free before sleep calmed racing thoughts.",
                    "Woke up refreshed with the highest HRV trend of the week.",
                    "Tap Back above to review your weekly wellness trends.",
                ),
                2 => (
                    "JOURNAL ENTRY  \u{00b7}  DEC 3",
                    "Steady  \u{00b7}  Caffeine Cutoff 14:00",
                    "Switched to herbal tea after lunch for effortless evening reading",
                    "Mood: Steady",
                    "Rituals: 5/5 Done",
                    "Cutting caffeine at 14:00 removed late-night restlessness completely.",
                    "Read 30 pages screen-free before lights out and slept straight through.",
                    "Tap Save above to bookmark this entry as a high-energy template day.",
                ),
                _ => (
                    "JOURNAL ENTRY  \u{00b7}  DEC 5",
                    "Energized  \u{00b7}  Morning Sunlight Walk",
                    "Hit 2,250 ml hydration before 17:00",
                    "Mood: Energized",
                    "14-Day Streak",
                    "A brisk 20-minute outdoor walk in morning daylight cleared brain fog immediately.",
                    "Steady hydration and midday posture stretch kept afternoon energy smooth.",
                    "All journal entries stay encrypted offline on this device.",
                ),
            },
            "skypulse" if zh => match detail_idx {
                100 | 200 => (
                    "空气质量详情  \u{00b7}  AQI 24 优",
                    "空气清新优良",
                    "PM2.5 5.8 \u{00b5}g/m\u{00b3}  \u{00b7}  PM10 12 \u{00b5}g/m\u{00b3}  \u{00b7}  能见度 16 公里",
                    "海风持续扩散污染物",
                    "极适宜户外跑步骑行",
                    "当前各项空气指标均处于优良区间，呼吸体感清透舒适。",
                    "西北方向稳定海风将在未来 24 小时继续维持低颗粒物浓度。",
                    "敏感人群也可放心开展户外运动与开窗通风。",
                ),
                101 => (
                    "紫外线指数  \u{00b7}  UV 6 较强",
                    "午间注意防晒保护",
                    "峰值时段 12:30 \u{2013} 14:30  \u{00b7}  当前晴朗少云",
                    "建议 SPF 30+ 防晒",
                    "佩戴太阳镜与遮阳帽",
                    "11:00 后紫外线逐步增强，13:30 前后达到当日最高值 6。",
                    "16:00 后紫外线迅速回落至安全水平，适宜海滨漫步。",
                    "户外骑行或徒步请每 2 小时补涂防晒。",
                ),
                102 => (
                    "风速与阵风  \u{00b7}  西北风 14 节",
                    "海湾清凉微风",
                    "平均风速 26 km/h  \u{00b7}  瞬时阵风 21 节",
                    "风向 285\u{00b0} 西北偏西",
                    "傍晚风力减弱至 8 节",
                    "午后受海陆温差影响风力略有增强，海滨区域体感略凉。",
                    "日落后风速明显回落，夜间转为轻柔微风。",
                    "户外出行建议备一件轻薄防风外套。",
                ),
                103 => (
                    "海平面气压  \u{00b7}  1018 hPa",
                    "高压脊平稳维持",
                    "过去 3 小时上升 +1.2 hPa  \u{00b7}  趋势稳定",
                    "无锋面过境信号",
                    "未来 48 小时以晴为主",
                    "稳定的副热带高压脊控制沿岸区域，带来高能见度与干爽体感。",
                    "预计周二前后气压小幅回落，届时可能迎来短暂沿海阵雨。",
                    "当前气压变化平缓，体感舒适。",
                ),
                104 => (
                    "露点与湿度  \u{00b7}  露点 11\u{00b0}C",
                    "相对湿度 58%  \u{00b7}  干爽宜人",
                    "体感温度与实际气温基本一致，无闷热感",
                    "清晨轻雾 09:30 消散",
                    "夜间湿度升至 72%",
                    "11\u{00b0}C 露点属于最舒适区间，户外步行清爽不黏腻。",
                    "午后空气湿度降至 48% 左右，建议适当补充水分。",
                    "晚间海雾仅停留在外海，市区保持晴朗。",
                ),
                105 | 201 => (
                    "日出日落与月相",
                    "日出 07:08  \u{00b7}  日落 16:52",
                    "白昼时长 9小时44分  \u{00b7}  盈凸月 78%",
                    "黄金拍摄时刻 16:14",
                    "蓝调时刻 17:02\u{2013}17:26",
                    "今日午后低云稀少，日落前后极易出现暖金色晚霞。",
                    "盈凸月于 15:10 升起，入夜后月光明亮清晰。",
                    "观景与摄影建议于 16:05 前抵达西向视野点。",
                ),
                202 => (
                    "海风与潮汐详情",
                    "西北涌浪 1.8 米 @ 13 秒",
                    "水温 14\u{00b0}C  \u{00b7}  高潮 11:42  \u{00b7}  低潮 18:19",
                    "离岸风面整洁",
                    "冲浪建议 4/3mm 湿衣",
                    "中周期西北涌浪波形整齐，上午退潮窗口浪面尤为干净。",
                    "傍晚 18:19 迎来低潮，适宜在礁石海滩漫步观潮。",
                    "下水前请注意观察近岸离岸流警示标志。",
                ),
                1 => ("未来 7 日预报  \u{00b7}  周日", "周日  \u{00b7}  阳光温暖", "最高 23\u{00b0}C  \u{00b7}  最低 12\u{00b0}C  \u{00b7}  降水概率 0%", "轻风 9 节", "全天晴朗少云", "清晨 12\u{00b0}C 清爽微凉，上午 10 点后迅速升温至 19\u{00b0}C。", "午后 23\u{00b0}C 为本周最暖和时段，极其适合郊游与露营。", "夜间晴朗无风，温度缓降至 14\u{00b0}C。"),
                2 => ("未来 7 日预报  \u{00b7}  周一", "周一  \u{00b7}  局部多云", "最高 20\u{00b0}C  \u{00b7}  最低 14\u{00b0}C  \u{00b7}  降水概率 15%", "西风 12 节", "午后高云增多", "上午维持多云间晴，气温 16\u{00b0}C 至 20\u{00b0}C 体感温和。", "下午薄云渐厚，紫外线减弱，户外活动舒适。", "夜间沿海偶有零星飘雨，外出可随身带伞。"),
                3 => ("未来 7 日预报  \u{00b7}  周二", "周二  \u{00b7}  沿海阵雨", "最高 17\u{00b0}C  \u{00b7}  最低 11\u{00b0}C  \u{00b7}  降水概率 65%", "西南风 18 节", "预计雨量 8 mm", "弱锋面于清晨抵近，上午 08:00 至 13:00 间歇性阵雨最明显。", "午后雨势转弱转为阴间多云，气温维持在 15\u{00b0}C 左右。", "晚间冷空气过境雨止转清，夜间降至 11\u{00b0}C。"),
                4 => ("未来 7 日预报  \u{00b7}  周三", "周三  \u{00b7}  雨过天晴", "最高 18\u{00b0}C  \u{00b7}  最低 10\u{00b0}C  \u{00b7}  降水概率 20%", "北风 11 节", "空气极度通透", "雨后清晨空气清新冰凉，能见度超过 20 公里。", "午后阳光回归，最高气温回升至 18\u{00b0}C。", "夜间温差较大，注意适时添衣保暖。"),
                5 => ("未来 7 日预报  \u{00b7}  周四", "周四  \u{00b7}  清爽晴空", "最高 21\u{00b0}C  \u{00b7}  最低 13\u{00b0}C  \u{00b7}  降水概率 5%", "西北风 10 节", "紫外线 6 较强", "全天碧空如洗，早晚清爽宜人，午间温暖舒适。", "海湾风浪平稳，适合户外跑步、骑行与摄影。", "傍晚金色晚霞概率高。"),
                6 => ("未来 7 日预报  \u{00b7}  周五", "周五  \u{00b7}  午后暖阳", "最高 23\u{00b0}C  \u{00b7}  最低 14\u{00b0}C  \u{00b7}  降水概率 0%", "微风 8 节", "周末好天气开启", "晴朗温暖一路延续至周末，午后最高 23\u{00b0}C。", "湿度适中，户外露台用餐与海滨散步体感极佳。", "夜间温暖舒适，保持在 15\u{00b0}C 左右。"),
                _ => (
                    "逐日气象详情  \u{00b7}  今天",
                    "今天  \u{00b7}  晴朗微风",
                    "最高 22\u{00b0}C  \u{00b7}  最低 13\u{00b0}C  \u{00b7}  AQI 24 优",
                    "西北风 14 节（阵风 21）",
                    "黄金时刻 16:14  \u{00b7}  紫外线 6",
                    "上午（08\u{2013}12时）：15\u{00b0}C 升至 19\u{00b0}C，沿海轻雾于 10 点前完全消散。",
                    "午后（12\u{2013}17时）：15 点前后达峰值 22\u{00b0}C，海湾能见度极佳。",
                    "傍晚（17\u{2013}22时）：日落后微凉至 15\u{00b0}C，外出建议备一件轻薄防风外套。",
                ),
            },
            "skypulse" => match detail_idx {
                100 | 200 => (
                    "AIR QUALITY  \u{00b7}  AQI 24 GOOD",
                    "Clean Coastal Breeze",
                    "PM2.5 5.8 \u{00b5}g/m\u{00b3}  \u{00b7}  PM10 12 \u{00b5}g/m\u{00b3}  \u{00b7}  Visibility 16 km",
                    "Steady Onshore Flush",
                    "Ideal for Outdoor Runs",
                    "All particulate and ozone sensors sit comfortably in the clean green tier.",
                    "Consistent WNW sea breeze will keep urban haze cleared for the next 24 hours.",
                    "Great air quality for outdoor training and open-window ventilation.",
                ),
                101 => (
                    "UV INDEX  \u{00b7}  6 HIGH",
                    "Peak Midday Sun Exposure",
                    "Peak Window 12:30 \u{2013} 14:30  \u{00b7}  Clear Sky",
                    "SPF 30+ Recommended",
                    "Sunglasses & Shade",
                    "UV climbs rapidly after 11:00 and peaks at index 6 around 13:30.",
                    "Levels drop back to low after 16:00 for comfortable golden-hour walks.",
                    "Reapply broad-spectrum sunscreen every 2 hours on water or open trails.",
                ),
                102 => (
                    "WIND & GUSTS  \u{00b7}  14 KT WNW",
                    "Crisp Bay Breeze",
                    "Sustained 26 km/h  \u{00b7}  Gusts to 21 kt",
                    "Bearing 285\u{00b0} WNW",
                    "Easing to 8 kt Dusk",
                    "Afternoon thermal gradient freshens the bay breeze between 14:00 and 17:00.",
                    "Winds settle calmly after sunset into a gentle coastal drift.",
                    "Pack a light wind shell if heading near the waterfront.",
                ),
                103 => (
                    "BAROMETRIC PRESSURE  \u{00b7}  1018 HPA",
                    "Steady High-Pressure Ridge",
                    "+1.2 hPa over last 3h  \u{00b7}  Rising Slowly",
                    "No Active Fronts",
                    "Dry 48h Window",
                    "A broad coastal ridge maintains crisp skies and high visibility across the region.",
                    "Pressure is forecast to dip modestly ahead of Tuesday's brief shower front.",
                    "Stable barometric curve with comfortable atmospheric feel.",
                ),
                104 => (
                    "DEW POINT  \u{00b7}  11\u{00b0}C",
                    "58% Relative Humidity  \u{00b7}  Crisp",
                    "Feels exactly like air temperature with zero mugginess",
                    "Morning Haze Clears 09:30",
                    "Overnight RH 72%",
                    "An 11\u{00b0}C dew point lands right in the sweet spot for effortless outdoor comfort.",
                    "Afternoon humidity dips near 48%; stay hydrated during sunny workouts.",
                    "Marine fog stays well offshore tonight.",
                ),
                105 | 201 => (
                    "SOLAR & LUNAR EPHEMERIS",
                    "Sunrise 07:08  \u{00b7}  Sunset 16:52",
                    "Daylight 9h 44m  \u{00b7}  Waxing Gibbous 78%",
                    "Golden Hour 16:14",
                    "Blue Hour 17:02 \u{2013} 17:26",
                    "Sparse high clouds set up vivid amber light along western horizons before sunset.",
                    "Waxing gibbous moon rises at 15:10 and shines brightly through clear evening skies.",
                    "Arrive at your overlook by 16:05 for peak golden light.",
                ),
                202 => (
                    "MARINE SWELL & TIDES",
                    "NW Swell 1.8m @ 13s",
                    "Water 14\u{00b0}C  \u{00b7}  High 11:42  \u{00b7}  Low 18:19",
                    "Clean Period Lines",
                    "4/3mm Wetsuit Advised",
                    "Mid-period NW groundswell produces lined-up sets through the late-morning ebb.",
                    "Low tide at 18:19 exposes tidepools cleanly for an evening shoreline walk.",
                    "Check local rip-current flags before entering the surf.",
                ),
                1 => ("7-DAY FORECAST  \u{00b7}  SUNDAY", "Sunday  \u{00b7}  Sunny & Warm", "High 23\u{00b0}C  \u{00b7}  Low 12\u{00b0}C  \u{00b7}  0% Rain", "Light Breeze 9 kt", "Warmest Day of Week", "Crisp 12\u{00b0}C sunrise warming swiftly past 19\u{00b0}C by mid-morning.", "23\u{00b0}C peak under clear blue skies — prime day for coastal trails.", "Calm starry night settling gently around 14\u{00b0}C."),
                2 => ("7-DAY FORECAST  \u{00b7}  MONDAY", "Monday  \u{00b7}  Partly Cloudy", "High 20\u{00b0}C  \u{00b7}  Low 14\u{00b0}C  \u{00b7}  15% Rain", "West Wind 12 kt", "High Clouds Afternoon", "Filtered sunshine through midday with mild 16\u{00b0}C to 20\u{00b0}C comfort.", "High marine clouds drift in late afternoon ahead of Tuesday's system.", "Small chance of overnight coastal drizzle."),
                3 => ("7-DAY FORECAST  \u{00b7}  TUESDAY", "Tuesday  \u{00b7}  Coastal Showers", "High 17\u{00b0}C  \u{00b7}  Low 11\u{00b0}C  \u{00b7}  65% Rain", "SW Wind 18 kt", "Est. Rainfall 8 mm", "Passing Pacific front brings steady morning showers between 08:00 and 13:00.", "Breaks of pale sun appear late afternoon as temperatures hover near 15\u{00b0}C.", "Skies clear briskly overnight dropping to 11\u{00b0}C."),
                4 => ("7-DAY FORECAST  \u{00b7}  WEDNESDAY", "Wednesday  \u{00b7}  Clearing Skies", "High 18\u{00b0}C  \u{00b7}  Low 10\u{00b0}C  \u{00b7}  20% Rain", "North Wind 11 kt", "Crystal Visibility", "Post-frontal morning brings razor-sharp visibility exceeding 20 km.", "Sunny afternoon rebounds to 18\u{00b0}C with crisp dry air.", "Cool evening — layer up after sunset."),
                5 => ("7-DAY FORECAST  \u{00b7}  THURSDAY", "Thursday  \u{00b7}  Crisp Sunshine", "High 21\u{00b0}C  \u{00b7}  Low 13\u{00b0}C  \u{00b7}  5% Rain", "NW Breeze 10 kt", "UV 6 High", "Wall-to-wall sunshine with effortless 21\u{00b0}C afternoon warmth.", "Calm bay waters and clear horizons make it ideal for cycling or sailing.", "High chance of vivid sunset glow."),
                6 => ("7-DAY FORECAST  \u{00b7}  FRIDAY", "Friday  \u{00b7}  Golden Afternoon", "High 23\u{00b0}C  \u{00b7}  Low 14\u{00b0}C  \u{00b7}  0% Rain", "Gentle Wind 8 kt", "Perfect Weekend Start", "Warm ridge builds right into the weekend with a bright 23\u{00b0}C high.", "Balanced humidity makes outdoor dining and evening walks effortless.", "Mild 15\u{00b0}C night under clear skies."),
                _ => (
                    "EXTENDED DAY BREAKDOWN  \u{00b7}  TODAY",
                    "Today  \u{00b7}  Bright & Breezy",
                    "High 22\u{00b0}C  \u{00b7}  Low 13\u{00b0}C  \u{00b7}  AQI 24 Good",
                    "Wind: 14 kt WNW (Gusts 21)",
                    "Golden Hour: 16:14  \u{00b7}  UV 6",
                    "Morning (08h\u{2013}12h): 15\u{00b0}C rising cleanly to 19\u{00b0}C with light coastal haze clearing by 10:00.",
                    "Afternoon (12h\u{2013}17h): Peak 22\u{00b0}C around 15:00 with crisp blue visibility across the bay.",
                    "Evening (17h\u{2013}22h): Gentle drop to 15\u{00b0}C; bring a light windbreaker after sunset.",
                ),
            },
            "parislumiere" if zh => match detail_idx {
                200 => (
                    "百年古法烘焙  \u{00b7}  巴黎十区",
                    "Du Pain et des Id\u{00e9}es",
                    "34 Rue Yves Toudic  \u{00b7}  M5 Jacques Bonsergent",
                    "周一至周五 06:45\u{2013}19:30",
                    "必点：开心果巧克力蜗牛卷",
                    "始于 1875 年的彩绘天花板历史面包坊，现烤朋友面包外脆里柔。",
                    "推荐买一只刚出炉的开心果蜗牛卷，步行两分钟到圣马丁运河岸边享用。",
                    "周末闭店，建议安排在工作日早晨前往避开长队。",
                ),
                201 | 2 => (
                    "雕塑花园  \u{00b7}  巴黎七区",
                    "罗丹美术馆与毕洪宅邸",
                    "瓦雷纳街 77 号  \u{00b7}  M13 Varenne",
                    "周二至周日 10:00\u{2013}18:30",
                    "花园门票：\u{20ac}14",
                    "三公顷法式玫瑰园林中陈列着《思想者》与《地狱之门》等传世青铜雕塑。",
                    "参观宅邸前可在栗树掩映的露天花园咖啡座小憩片刻。",
                    "南侧倒影池可直接远眺荣军院金色穹顶。",
                ),
                202 => (
                    "左岸传奇书店  \u{00b7}  巴黎五区",
                    "莎士比亚书店 Shakespeare & Co.",
                    "37 Rue de la B\u{00fb}cherie  \u{00b7}  M4 Saint-Michel",
                    "每日 10:00 \u{2013} 20:00",
                    "正对巴黎圣母院",
                    "百年独立英文书店，木质书架间藏着古老阅读阁楼与复古钢琴。",
                    "购书后别忘了请店员在扉页盖上标志性的莎士比亚头像藏书印。",
                    "隔壁书店咖啡馆可点一杯热拿铁欣赏塞纳河景。",
                ),
                100..=105 => match detail_idx - 100 {
                    0 => ("左岸漫步第 01 站  \u{00b7}  0.0 公里", "新桥 Pont Neuf", "西岱岛西端  \u{00b7}  M7 Pont Neuf", "建于 1607 年", "巴黎最古老石桥", "虽名为新桥，却是塞纳河上现存最古老的石拱桥，半圆形石凳视野开阔。", "由此向南步入左岸河堤，正式开启 3.2 公里文艺漫步。", "下一站：孔蒂河岸绿色旧书摊（步行 7 分钟）。"),
                    1 => ("左岸漫步第 02 站  \u{00b7}  0.6 公里", "塞纳河畔旧书摊", "Quai de Conti  \u{00b7}  法兰西学院门前", "墨绿色铁箱书柜", "百年非遗文化景观", "沿河岸排列的旧书摊藏着绝版法语画册、老明信片与铜版画。", "午后阳光斜射河面，最适合慢慢翻阅老巴黎摄影集。", "下一站：转入塞纳街艺术画廊（步行 6 分钟）。"),
                    2 => ("左岸漫步第 03 站  \u{00b7}  1.2 公里", "塞纳街艺术画廊", "Rue de Seine  \u{00b7}  巴黎六区", "独立画廊与胶片冲印", "免费推门观展", "这条安静的左岸小街汇聚了数十家摄影、版画与现当代设计画廊。", "多数画廊欢迎自由参观，氛围优雅从容。", "下一站：花神咖啡馆露台小憩（步行 6 分钟）。"),
                    3 => ("左岸漫步第 04 站  \u{00b7}  1.8 公里", "花神咖啡馆露台", "圣日耳曼大道 172 号  \u{00b7}  M4 Od\u{00e9}on", "1887 年文学地标", "推荐热巧克力配可颂", "坐在经典的藤椅露台歇脚，感受圣日耳曼街区悠闲的咖啡文化。", "二层红皮卡座安静雅致，适合写几张明信片。", "下一站：卢森堡公园美第奇喷泉（步行 8 分钟）。"),
                    4 => ("左岸漫步第 05 站  \u{00b7}  2.5 公里", "卢森堡公园喷泉", "Jardin du Luxembourg  \u{00b7}  巴黎六区", "免费入园", "标志性墨绿铁椅", "美第奇喷泉隐于高大梧桐树荫下，水池倒映着百年石雕与落叶。", "拉一把绿色铁椅坐在池畔晒太阳，是巴黎人最爱的午后仪式。", "下一站：奥德翁书店与小酒馆（步行 8 分钟）。"),
                    _ => ("左岸漫步第 06 站  \u{00b7}  3.2 公里", "奥德翁书店与酒馆", "Carrefour de l'Od\u{00e9}on  \u{00b7}  M4/M10", "漫步终点", "傍晚开胃酒推荐", "在奥德翁剧院周边逛完法语独立书店，走进小酒馆点一杯卢瓦尔白葡萄酒。", "搭配孔泰奶酪与法棍切片，为左岸黄昏画上完美句号。", "点击右上角收藏可永久保存本条漫步贴士。"),
                },
                1 => (
                    "左岸传奇咖啡馆  \u{00b7}  巴黎六区",
                    "花神咖啡馆 Caf\u{00e9} de Flore",
                    "圣日耳曼大道 172 号  \u{00b7}  M4 Od\u{00e9}on",
                    "每日 07:30 \u{2013} 01:30",
                    "推荐：奶泡咖啡 + 黄油烤面包",
                    "建议 08:45 前落座转角藤椅露台，享受清晨宁静的圣日耳曼街景。",
                    "二层保留 1887 年经典红色皮椅与装饰艺术风格镜面内饰。",
                    "步行 3 分钟即达塞纳街画廊，向南 7 分钟可至卢森堡公园。",
                ),
                _ => (
                    "百年广场瑰宝  \u{00b7}  玛黑区",
                    "孚日广场 Place des Vosges",
                    "巴黎四区  \u{00b7}  M1 Saint-Paul",
                    "建于 1605\u{2013}1612 年",
                    "拱廊画廊  \u{00b7}  雨果故居",
                    "巴黎最古老的规划广场，红砖立面、石板屋顶与拱形回廊对称雅致。",
                    "逛完北侧独立画廊后，可在中央菩提树草坪享受阳光。",
                    "贴士：傍晚可在拱廊下的 Carette 品尝招牌热巧克力与马卡龙。",
                ),
            },
            "parislumiere" => match detail_idx {
                200 => (
                    "HISTORIC BOULANGERIE  \u{00b7}  10TH ARR.",
                    "Du Pain et des Id\u{00e9}es",
                    "34 Rue Yves Toudic  \u{00b7}  M5 Jacques Bonsergent",
                    "Mon\u{2013}Fri 06:45 \u{2013} 19:30",
                    "Order: Pistachio Escargot",
                    "1875 painted-ceiling neighborhood bakery beloved for crisp Pain des Amis loaves.",
                    "Grab a warm pistachio-chocolate escargot and walk 2 blocks east to Canal Saint-Martin.",
                    "Closed weekends — plan a weekday morning stop before lines form.",
                ),
                201 | 2 => (
                    "SCULPTURE GARDEN  \u{00b7}  7TH ARR.",
                    "Mus\u{00e9}e Rodin & H\u{00f4}tel Biron",
                    "77 Rue de Varenne  \u{00b7}  M13 Varenne",
                    "Open Tue\u{2013}Sun 10:00 \u{2013} 18:30",
                    "Garden Ticket: \u{20ac}14",
                    "Three hectares of manicured rose gardens framing The Thinker and The Gates of Hell.",
                    "Stop at the shaded outdoor garden caf\u{00e9} beneath the chestnut trees before touring the mansion.",
                    "Direct gold-dome view of Les Invalides from the south reflecting pool.",
                ),
                202 => (
                    "LEFT BANK BOOKSHOP  \u{00b7}  5TH ARR.",
                    "Shakespeare and Company",
                    "37 Rue de la B\u{00fb}cherie  \u{00b7}  M4 Saint-Michel",
                    "Open Daily 10:00 \u{2013} 20:00",
                    "Facing Notre-Dame",
                    "Iconic independent English bookshop with upstairs reading alcoves and a vintage piano.",
                    "Ask the desk to stamp the inside cover of any book you purchase with the shop seal.",
                    "Pair a visit with a riverside espresso at the adjacent bookshop caf\u{00e9}.",
                ),
                100..=105 => match detail_idx - 100 {
                    0 => ("WALK STOP 01  \u{00b7}  0.0 KM", "Pont Neuf", "Western tip of \u{00ce}le de la Cit\u{00e9}  \u{00b7}  M7", "Completed 1607", "Oldest Standing Bridge", "Despite its name, Pont Neuf is Paris's oldest stone bridge with semi-circular river balconies.", "Cross onto the Left Bank embankment to begin the 3.2 km literary stroll.", "Next stop: Quai de Conti Bouquinistes (7 min walk)."),
                    1 => ("WALK STOP 02  \u{00b7}  0.6 KM", "Quai de Conti Bouquinistes", "Outside Institut de France", "Forest-Green Boxes", "UNESCO Riverside Heritage", "Browse centuries-old riverside bookstalls filled with vintage prints, maps, and paperbacks.", "Afternoon light reflects softly off the Seine beside the stone parapet.", "Next stop: Turn south into Rue de Seine galleries (6 min)."),
                    2 => ("WALK STOP 03  \u{00b7}  1.2 KM", "Rue de Seine Galleries", "6th Arrondissement", "Prints & Photography", "Free Gallery Browsing", "An intimate Left Bank lane lined with independent fine-art, photography, and design galleries.", "Doors stay open to curious strollers all afternoon.", "Next stop: Caf\u{00e9} de Flore terrace (6 min walk)."),
                    3 => ("WALK STOP 04  \u{00b7}  1.8 KM", "Caf\u{00e9} de Flore Terrace", "172 Blvd Saint-Germain  \u{00b7}  M4 Od\u{00e9}on", "Since 1887", "Order: Chocolat Chaud", "Pause in the wicker corner seats to watch Saint-Germain life drift by.", "Head upstairs to the quiet mahogany-mirrored salon if the terrace is full.", "Next stop: Jardin du Luxembourg (8 min south)."),
                    4 => ("WALK STOP 05  \u{00b7}  2.5 KM", "Jardin du Luxembourg", "6th Arrondissement  \u{00b7}  Medici Fountain", "Free Admission", "Iconic Green Chairs", "Shaded by towering plane trees, the 17th-century Medici Fountain is Paris's quietest refuge.", "Pull a movable green iron chair beside the basin for an unhurried pause.", "Next stop: Od\u{00e9}on bookshops & wine bars (8 min)."),
                    _ => ("WALK STOP 06  \u{00b7}  3.2 KM", "Od\u{00e9}on Bookshops & Wine", "Carrefour de l'Od\u{00e9}on  \u{00b7}  M4 / M10", "Walk Finale", "Aperitif Hour", "Celebrate finishing the walk with warm comt\u{00e9} and a crisp glass of Loire chenin blanc.", "Independent cinema houses and late-night bookshops stay lively past 22:00.", "Tap Save above to keep this stop pinned offline."),
                },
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
            "pulsewire" if zh => match detail_idx {
                1 | 8 | 201 => (
                    "RUST 与 WASM 深度解读  \u{00b7}  318 赞",
                    "Rust 1.97 大幅提速 Wasm 组件构建",
                    "blog.rust-lang.org  \u{00b7}  5 分钟阅读  \u{00b7}  142 条讨论",
                    "链接耗时下降 38%",
                    "零拷贝组件接口",
                    "核心信号：并行接口降级与增量组件链接让二次构建降至 900 毫秒以内。",
                    "工程价值：沙盒移动插件加载小于 12 毫秒，严格权限隔离且无卡顿。",
                    "社区反馈：从脚本桥接迁移的团队冷启动内存占用降低了 6 倍。",
                ),
                9 => (
                    "系统与内核架构  \u{00b7}  164 赞",
                    "零拷贝跨进程低延迟音频引擎",
                    "lwn.net  \u{00b7}  5 分钟阅读  \u{00b7}  43 条讨论",
                    "抖动 < 0.2 ms",
                    "无锁环形缓冲",
                    "核心信号：通过共享内存无锁环形队列消除实时音频线程的锁竞争。",
                    "工程价值：在高负载后台编译场景下依旧保持零爆音稳定输出。",
                    "社区反馈：移动端低延迟语音识别与回放管线延迟减半。",
                ),
                3 | 10 => (
                    "移动图形与 RUST  \u{00b7}  198 赞",
                    "用 Rust 编写跨平台高性能图形着色器",
                    "makepad.dev  \u{00b7}  3 分钟阅读  \u{00b7}  76 条讨论",
                    "120Hz 稳帧",
                    "GLES 3.2 / Metal / Vulkan",
                    "核心信号：一套 Rust DSL 同步编译至 Metal、Vulkan 与移动 GLES 3.2。",
                    "工程价值：彻底摆脱 WebView 桥接开销，首帧启动低于 100 毫秒。",
                    "社区反馈：单二进制体积精简，在鸿蒙与桌面端均实现丝滑手势惯性。",
                ),
                2 | 12 | 13 | 14 | 202 => (
                    "芯片与图形架构  \u{00b7}  245 赞",
                    "移动 GPU 片上缓存编译器揭秘",
                    "chipsandcheese.com  \u{00b7}  6 分钟阅读  \u{00b7}  98 条讨论",
                    "片上带宽提升 4 倍",
                    "120Hz 低功耗渲染",
                    "核心信号：消除多余离片缓冲拷贝可让数据常驻片上内存，稳跑 120Hz。",
                    "渲染工艺：以平滑代数衰减替代重型函数，大幅提升手机持续续航与温控。",
                    "社区反馈：事件驱动零帧空闲机制让旗舰机持续流畅且不发烫。",
                ),
                5 | 6 => (
                    "端侧 AI 深度早报  \u{00b7}  279 赞",
                    "端侧投机解码与 4-Bit 视觉编码器突破",
                    "huggingface.co  \u{00b7}  4 分钟阅读  \u{00b7}  88 条讨论",
                    "延迟降低 4.2 倍",
                    "统一内存零拷贝",
                    "核心信号：草稿头投机解码在手机统一内存上成倍拉高有效吞吐。",
                    "架构亮点：4-bit 轻量化多模态视觉编码器可直接离线理解屏幕截图。",
                    "社区反馈：无需云端往返即可实现实时 UI 诊断与语音修改。",
                ),
                _ => (
                    "端侧 AI 深度早报  \u{00b7}  482 赞",
                    "开源推理模型端侧速度突破 120 tok/s",
                    "arxiv.org  \u{00b7}  4 分钟阅读  \u{00b7}  219 条讨论",
                    "吞吐量 120 tok/s",
                    "手机 NPU 功耗 3.8W",
                    "核心信号：4-bit 分组量化结合投机解码草稿头，让离线实时推理成为现实。",
                    "架构亮点：共享上下文缓存压缩使 32K 上下文仅占 1.4 GB 内存。",
                    "社区反馈：端侧语音直接生成应用响应速度首次超越云端往返。",
                ),
            },
            "pulsewire" => match detail_idx {
                1 | 8 | 201 => (
                    "RUST & WASM BRIEFING  \u{00b7}  318 PTS",
                    "Rust 1.97 Speeds Up Wasm Component Builds",
                    "blog.rust-lang.org  \u{00b7}  5 min read  \u{00b7}  142 comments",
                    "Link Time: -38% Faster",
                    "Zero-Copy Component ABI",
                    "Key Signal: Parallel WIT interface lowering and incremental component linking drop rebuild loops below 900ms.",
                    "Engineering Impact: Sandboxed mobile plugins now load in < 12ms with strict capability manifests and zero GC pauses.",
                    "Top Community Takeaway: Teams migrating from JS bridges saw a 6x drop in cold-start memory overhead.",
                ),
                9 => (
                    "SYSTEMS & AUDIO  \u{00b7}  164 PTS",
                    "Zero-Copy IPC Audio Engines",
                    "lwn.net  \u{00b7}  5 min read  \u{00b7}  43 comments",
                    "Jitter < 0.2 ms",
                    "Lock-Free Ring Buffer",
                    "Key Signal: Shared-memory lock-free ring buffers eliminate mutex stalls on real-time audio threads.",
                    "Engineering Impact: Glitch-free voice capture and playback even during peak CPU compilation bursts.",
                    "Top Community Takeaway: Cuts end-to-end mobile voice-input latency in half.",
                ),
                3 | 10 => (
                    "PORTABLE GPU SHADERS  \u{00b7}  198 PTS",
                    "Writing Portable GLES 3.2 Shaders in Rust",
                    "makepad.dev  \u{00b7}  3 min read  \u{00b7}  76 comments",
                    "120Hz Native Frame Pacing",
                    "GLES 3.2 / Metal / Vulkan",
                    "Key Signal: A single Rust shader DSL compiles cleanly across Metal, Vulkan, and mobile GLES 3.2.",
                    "Engineering Impact: Removes WebView bridge latency with sub-100ms cold start.",
                    "Top Community Takeaway: Smooth spring physics and 0-FPS idle across phones and desktops.",
                ),
                2 | 12 | 13 | 14 | 202 => (
                    "SILICON ARCHITECTURE  \u{00b7}  245 PTS",
                    "Inside Mobile Tile-Memory GPU Compilers",
                    "chipsandcheese.com  \u{00b7}  6 min read  \u{00b7}  98 comments",
                    "Tile SRAM: 4x Bandwidth",
                    "GLES 3.2 / Vulkan Mobile",
                    "Key Signal: Eliminating redundant off-screen FBO roundtrips keeps tile memory resident on-chip at 120Hz.",
                    "Shader Craft: Replacing per-pixel transcendental exp()/pow() chains with algebraic falloffs boosts CU occupancy 2.4x.",
                    "Top Community Takeaway: Event-driven 0-FPS idle loops double sustained thermal headroom on flagship phones.",
                ),
                5 | 6 => (
                    "EDGE AI RESEARCH  \u{00b7}  279 PTS",
                    "Speculative Decoding & 4-Bit Vision on Mobile NPUs",
                    "huggingface.co  \u{00b7}  4 min read  \u{00b7}  88 comments",
                    "4.2x Lower Latency",
                    "Unified Memory Zero-Copy",
                    "Key Signal: Lightweight draft heads unlock speculative token verification directly on mobile NPUs.",
                    "Architecture: 4-bit quantized vision encoders analyze UI screens offline in under 200ms.",
                    "Top Community Takeaway: Makes responsive local voice-to-UI refinement genuinely practical.",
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
            "pocket_ledger" => match (zh, detail_idx % 3) {
                (true, 1) => (
                    "账单消费详情  \u{00b7}  餐饮咖啡",
                    "蓝瓶精品咖啡  \u{00b7}  -\u{00a5}6.50",
                    "餐饮咖啡  \u{00b7}  今天 08:42  \u{00b7}  免密支付",
                    "预算状态：进度正常",
                    "本月餐饮已用 52%",
                    "每日小额高频支出自动归类，支持一键快捷记账并实时计入月度趋势。",
                    "本周咖啡与外食总额较上周减少 14%，继续保持可达成月度储蓄目标。",
                    "点击左上角返回可回到流水列表，或在总览页继续记一笔。",
                ),
                (true, 2) => (
                    "账单消费详情  \u{00b7}  交通出行",
                    "地铁公交卡充值  \u{00b7}  -\u{00a5}11.25",
                    "交通出行  \u{00b7}  昨天 08:22  \u{00b7}  自动续充",
                    "预算状态：远低于上限",
                    "本月交通已用 42%",
                    "通勤账单已启用自动周期分类，所有数据 100% 存储在本地沙盒。",
                    "月度通勤预计支出 \u{00a5}135，低于 \u{00a5}180 预算上限。",
                    "点击左上角返回可查看全部预算分类与储蓄洞察。",
                ),
                (true, _) => (
                    "账单消费详情  \u{00b7}  生鲜买菜",
                    "全食生鲜超市  \u{00b7}  -\u{00a5}68.40",
                    "生鲜买菜  \u{00b7}  今天 12:14  \u{00b7}  手机支付",
                    "预算状态：进度正常",
                    "本月生鲜已用 63%",
                    "所有记账记录均保存在设备本地沙盒，无网络依赖，支持一键中英文切换。",
                    "本月餐饮与生鲜支出较上月下降 12%，预计本月底可结余 \u{00a5}1,160。",
                    "点击顶部返回键可回到多页账本，或在底部切换总览/流水/预算/洞察。",
                ),
                (false, 1) => (
                    "TRANSACTION RECEIPT  \u{00b7}  DINING",
                    "Blue Bottle Coffee  \u{00b7}  -$6.50",
                    "Dining & Coffee  \u{00b7}  Today 08:42  \u{00b7}  Tap Pay",
                    "Category: 52% of Cap",
                    "Under Monthly Budget",
                    "Automatic category tagging tracks daily micro-spends cleanly with zero cloud sync required.",
                    "Dining spend is down 14% vs last week, keeping your 34.2% monthly savings rate on target.",
                    "Tap Back above to return to Activity, or tap Overview to log another quick expense.",
                ),
                (false, 2) => (
                    "TRANSACTION RECEIPT  \u{00b7}  TRANSIT",
                    "Caltrain Clipper Pass  \u{00b7}  -$11.25",
                    "Transit & Fuel  \u{00b7}  Yesterday 08:22  \u{00b7}  Auto-reload",
                    "Category: 42% of Cap",
                    "Recurring Commute",
                    "Recurring transit passes are grouped automatically into your monthly commute projection.",
                    "Projected transit spend for December is $135 out of your $180 budget cap.",
                    "Tap Back above to inspect other categories or your full savings breakdown.",
                ),
                (false, _) => (
                    "TRANSACTION RECEIPT  \u{00b7}  GROCERIES",
                    "Whole Foods Market  \u{00b7}  -$68.40",
                    "Groceries  \u{00b7}  Today 12:14  \u{00b7}  Apple Pay",
                    "Category: 63% of Cap",
                    "Offline Private Ledger",
                    "Every expense stays privately encrypted on your device with instant category rollup.",
                    "Grocery spend is tracking 12% lower than last month, projecting $1,160 monthly savings.",
                    "Tap Back above to return to your multi-page ledger, or switch tabs below anytime.",
                ),
            },
            _ if zh => (
                "项目详情与记录",
                "本地实时同步  \u{00b7}  中文界面",
                "已开启中文 / 双语界面  \u{00b7}  100% 本地离线运行",
                "状态：正常运行",
                "语言：中文 / 双语",
                "所有应用数据均安全保存在本机沙盒中，零延迟响应，随时可离线查看与修改。",
                if is_template_preview {
                    "点击底部「Make App with Template」即可基于此模版创建属于你的专属应用。"
                } else {
                    "点击顶部「运行 ▶」即可直接安装并启动完整应用，体验流畅交互。"
                },
                "点击左上角返回可回到多页预览，或继续用语音与文字添加新功能。",
            ),
            _ => (
                "ITEM DETAIL & HISTORY",
                "Daily Activity & Insights",
                "Synced locally  \u{00b7}  100% offline storage",
                "Status: On Track",
                "Streak: 14 Days Active",
                "All records stay encrypted in your local device sandbox with instant zero-latency search.",
                "Weekly trend shows consistent morning momentum (+18% vs prior two weeks).",
                if is_template_preview {
                    "Tap Make App with Template below to create your own customizable app."
                } else {
                    "Tap Back above to return to your multi-page view, or switch tabs below anytime."
                },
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
