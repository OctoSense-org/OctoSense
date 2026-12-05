//! OctoSense Studio — First-class creator app (ADR 0016).
//!
//! Guides everyday users from a spoken or typed idea through visual style
//! selection, live interactive refinement, deterministic pre-flight checks,
//! persistent Creator Sandbox Home install, share pack export, and App Hub
//! publishing — rendered with real Makepad GPU shaders following the ≥ 95/100
//! Liquid Glass UX specification.

pub mod store;
pub mod templates;

use crate::{
    shell::{
        alpha, rgb,
        ui::{contains, rect, HAlign, ShellDraw},
        ShellTokens,
    },
    voice_input::{self, VoiceSnapshot, VoiceTarget},
};
use makepad_app_module::{
    makepad_ai_services::wire::{ServiceCall, ServiceManifest, ToolResult},
    AppModule, ExecOutcome, InstanceHandles, InstanceParts, OpenSchema, ServiceExecutor,
    ValidatedOpen,
};
use makepad_widgets::{
    makepad_platform::event::{KeyCode, TouchState},
    *,
};
use std::time::Instant;
use store::{PreflightReport, ProjectStage, ShellAction, StudioProject};
use templates::{StylePreset, TemplateCategory, TEMPLATES};

pub struct StudioCreatorModule;
pub static STUDIO_CREATOR_MODULE: StudioCreatorModule = StudioCreatorModule;

impl AppModule for StudioCreatorModule {
    fn id(&self) -> &'static str {
        "studio"
    }
    fn label(&self) -> &'static str {
        "Studio"
    }
    fn register(&self, vm: &mut ScriptVm) {
        for (name, source) in [
            ("base", crate::theme::BUNDLED_TOKYO_NIGHT_SPLASH.to_string()),
            (
                "shell",
                crate::theme::shell_splash_block(crate::theme::BUNDLED_TOKYO_NIGHT_SPLASH),
            ),
        ] {
            let mut code = source
                .lines()
                .skip_while(|line| line.trim().is_empty() || line.trim().starts_with("//"))
                .collect::<Vec<_>>()
                .join("\n");
            code.push_str("\ntrue\n");
            vm.eval(ScriptMod {
                cargo_manifest_path: env!("CARGO_MANIFEST_DIR").into(),
                module_path: name.into(),
                file: "theme.splash".into(),
                line: 0,
                column: 0,
                code,
                values: vec![],
            });
        }
        crate::shell::ui::script_mod(vm);
        script_mod(vm);
    }
    fn open_schema(&self) -> OpenSchema {
        OpenSchema::new(1)
    }
    fn capabilities(&self) -> &'static [&'static str] {
        &[]
    }
    fn create(
        &self,
        vm: &mut ScriptVm,
        _open: ValidatedOpen,
        _handles: InstanceHandles,
    ) -> InstanceParts {
        let root = vm.eval(script! {
            use mod.widgets.*
            StudioAppView{}
        });
        let root = WidgetRef::script_from_value(vm, root);
        InstanceParts {
            root,
            executor: Box::new(StudioCreatorExecutor),
            shutdown: Box::new(|_| {}),
        }
    }
}

struct StudioCreatorExecutor;

impl ServiceExecutor for StudioCreatorExecutor {
    fn manifest(&self) -> ServiceManifest {
        ServiceManifest::new(
            "studio",
            "OctoSense Studio",
            "First-class creator studio for building, refining, and publishing Splash apps.",
        )
    }
    fn execute(&mut self, _cx: &mut Cx, call: &ServiceCall) -> ExecOutcome {
        ExecOutcome::Done(ToolResult::unavailable(
            &call.call_id,
            "OctoSense Studio tools are driven directly by the creator UI",
        ))
    }
}

script_mod! {
    use mod.prelude.widgets_internal.*
    use mod.widgets.*

    // Animated midnight-indigo liquid-glass aurora hero + 3D shaded orb + double orbital rings.
    // mode: 0 = Home hero (orb on right), 1 = Developing centered water orb + selection halo,
    //       2 = Sunset Tide preview, 3 = Publish launch hero gradient.
    set_type_default() do #(DrawStudioAurora::script_shader(vm)) {
        ..mod.draw.DrawQuad
        color_a: #x0d142e
        color_b: #x2c1b59
        orb_a: #x4ee6ff
        orb_b: #x9d6bff
        radius: 26.0
        time: 0.0
        mode: 0.0
        pixel: fn() {
            let p = self.pos * self.rect_size
            let sdf = Sdf2d.viewport(p)
            sdf.box(0.0, 0.0, self.rect_size.x, self.rect_size.y, self.radius * 0.5)

            let drift = sin(self.time * 0.8) * 0.08
            let grad_t = clamp(self.pos.x * 0.72 + self.pos.y * 0.48 + drift, 0.0, 1.0)
            let bg = mix(self.color_a, self.color_b, grad_t)

            if self.mode < 1.5 {
                // Modes 0 (Home Hero) and 1 (Developing Orb Stage)
                let cx_frac = if self.mode < 0.5 { 0.80 } else { 0.50 }
                let cy_frac = if self.mode < 0.5 { 0.41 } else { 0.50 }
                let center = vec2(self.rect_size.x * cx_frac, self.rect_size.y * cy_frac)
                let r_scale = if self.mode < 0.5 { 0.29 } else { 0.35 }
                let r = min(self.rect_size.x, self.rect_size.y) * r_scale
                let delta = p - center
                let d = length(delta)

                // Ambient nebula aura behind orb
                let aura = exp(-d / max(r * 1.35, 1.0)) * 0.42
                var col = bg + mix(self.orb_a, self.orb_b, clamp(self.pos.y, 0.0, 1.0)) * aura

                // Back orbital ring
                let a1 = -0.44 + sin(self.time * 0.6) * 0.05
                let c1 = cos(a1)
                let s1 = sin(a1)
                let r1 = vec2(delta.x * c1 - delta.y * s1, (delta.x * s1 + delta.y * c1) * 2.35)
                let d_ring1 = abs(length(r1) - r * 1.34)
                let ring1 = exp(-d_ring1 * 0.52) * 0.65
                col = col + mix(self.orb_a, vec4(0.95, 0.78, 1.0, 1.0), self.pos.x) * ring1

                // 3D liquid glass sphere
                if d < r {
                    let n = delta / max(r, 1.0)
                    let z = sqrt(max(1.0 - dot(n, n), 0.0))
                    let wave = sin(n.x * 4.5 + self.time * 1.6) * 0.06
                    let sphere_t = clamp((n.y + wave) * 0.52 + 0.50, 0.0, 1.0)
                    let base = mix(self.orb_a, self.orb_b, sphere_t)
                    let fresnel = pow(max(1.0 - z, 0.0001), 2.3)
                    let spec1 = exp(-length(n - vec2(-0.30, -0.34)) * 3.8) * 0.82
                    let spec2 = exp(-length(n - vec2(0.32, 0.36)) * 4.5) * 0.28
                    let inner_col = mix(base * (0.72 + 0.28 * z), vec4(1.0, 1.0, 1.0, 1.0), clamp(spec1 + fresnel * 0.48, 0.0, 1.0))
                    col = inner_col + vec4(0.85, 0.72, 1.0, 1.0) * spec2
                }

                // Front crossing orbital ring
                let a2 = 0.28 - sin(self.time * 0.5) * 0.04
                let c2 = cos(a2)
                let s2 = sin(a2)
                let r2 = vec2(delta.x * c2 - delta.y * s2, (delta.x * s2 + delta.y * c2) * 2.55)
                let d_ring2 = abs(length(r2) - r * 1.24)
                let front_mask = clamp((delta.y + r * 0.2) / max(r * 0.5, 1.0), 0.25, 1.0)
                let ring2 = exp(-d_ring2 * 0.62) * 0.58 * front_mask
                col = col + vec4(0.76, 0.96, 1.0, 1.0) * ring2

                // Top specular glass rim along card edge
                let top_rim = exp(-p.y * 0.22) * 0.14
                col = col + vec4(1.0, 1.0, 1.0, 1.0) * top_rim

                sdf.fill(vec4(col.rgb, 1.0))
            } else if self.mode < 2.5 {
                // Mode 2: Sunset Tide visual style thumbnail
                let sun_c = vec2(self.rect_size.x * 0.50, self.rect_size.y * 0.44)
                let sun_r = min(self.rect_size.x, self.rect_size.y) * 0.22
                let sun_d = length(p - sun_c)
                var col = bg + vec4(1.0, 0.85, 0.72, 1.0) * exp(-sun_d / max(sun_r * 1.4, 1.0)) * 0.48
                if sun_d < sun_r {
                    col = mix(vec4(1.0, 0.92, 0.76, 1.0), vec4(0.98, 0.66, 0.68, 1.0), clamp((p.y - sun_c.y) / max(sun_r, 1.0) + 0.5, 0.0, 1.0))
                }
                let wave1 = self.rect_size.y * 0.56 + sin(self.pos.x * 8.0 + self.time * 1.1) * 4.5
                let wave2 = self.rect_size.y * 0.68 + sin(self.pos.x * 6.0 - self.time * 0.9) * 5.0
                if p.y > wave1 {
                    col = mix(col, vec4(0.26, 0.23, 0.52, 1.0), 0.78)
                }
                if p.y > wave2 {
                    col = mix(col, vec4(0.08, 0.45, 0.64, 1.0), 0.90)
                }
                sdf.fill(vec4(col.rgb, 1.0))
            } else {
                // Mode 3: Publish to App Hub electric indigo-blue hero card
                let sweep = exp(-abs(self.pos.x * 0.7 + self.pos.y * 0.4 - 0.55 - sin(self.time * 0.7) * 0.06) * 4.2) * 0.22
                var col = bg + vec4(0.45, 0.82, 1.0, 1.0) * sweep
                let top_rim = exp(-p.y * 0.20) * 0.16
                col = col + vec4(1.0, 1.0, 1.0, 1.0) * top_rim
                sdf.fill(vec4(col.rgb, 1.0))
            }
            return sdf.result
        }
    }

    // Elevated frosted/pastel Liquid-Glass card with soft rim & optional active selection ring.
    set_type_default() do #(DrawStudioCard::script_shader(vm)) {
        ..mod.draw.DrawQuad
        color: #xffffff
        border_color: #xe2e8f0
        border_width: 1.0
        radius: 20.0
        selected: 0.0
        pixel: fn() {
            let p = self.pos * self.rect_size
            let sdf = Sdf2d.viewport(p)
            let bw = if self.selected > 0.5 { 2.4 } else { self.border_width }
            let inset = bw * 0.5
            sdf.box(
                inset,
                inset,
                max(self.rect_size.x - bw, 1.0),
                max(self.rect_size.y - bw, 1.0),
                self.radius * 0.5
            )
            let sheen = exp(-p.y * 0.06) * 0.04
            let fill = vec4(clamp(self.color.rgb + vec3(sheen, sheen, sheen), vec3(0.0, 0.0, 0.0), vec3(1.0, 1.0, 1.0)), self.color.w)
            sdf.fill_keep(fill)
            let stroke_col = if self.selected > 0.5 {
                vec4(0.055, 0.647, 0.914, 1.0)
            } else {
                self.border_color
            }
            if bw > 0.01 {
                sdf.stroke(stroke_col, bw)
            }
            return sdf.result
        }
    }

    // Smooth gradient pill button / active stepper pill.
    set_type_default() do #(DrawStudioGradPill::script_shader(vm)) {
        ..mod.draw.DrawQuad
        color_a: #x0ea5e9
        color_b: #x2563eb
        radius: 22.0
        pixel: fn() {
            let p = self.pos * self.rect_size
            let sdf = Sdf2d.viewport(p)
            sdf.box(0.0, 0.0, self.rect_size.x, self.rect_size.y, self.radius * 0.5)
            let c = mix(self.color_a, self.color_b, clamp(self.pos.x * 0.85 + self.pos.y * 0.25, 0.0, 1.0))
            let top = exp(-p.y * 0.16) * 0.14
            sdf.fill(vec4(c.rgb + vec3(top, top, top), c.w))
            return sdf.result
        }
    }

    // Crisp procedural GPU icons (orb, zen rings, habit dots, ledger bars, focus ring, sparkle, mic, rocket, home, qr).
    set_type_default() do #(DrawStudioIcon::script_shader(vm)) {
        ..mod.draw.DrawQuad
        color_a: #x38bdf8
        color_b: #x818cf8
        kind: 0.0
        time: 0.0
        pixel: fn() {
            let s = min(self.rect_size.x, self.rect_size.y)
            let c = self.rect_size * 0.5
            let p = self.pos * self.rect_size
            let u = (p - c) / max(s * 0.5, 1.0)
            let sdf = Sdf2d.viewport(p)

            if self.kind < 0.5 {
                // 0: 3D Water Orb
                sdf.circle(c.x, c.y, s * 0.42)
                let col = mix(self.color_a, self.color_b, clamp(u.y * 0.55 + 0.5, 0.0, 1.0))
                let spec = exp(-length(u - vec2(-0.28, -0.32)) * 4.0) * 0.78
                sdf.fill(vec4(mix(col.rgb, vec3(1.0, 1.0, 1.0), spec), 1.0))
                return sdf.result
            } else if self.kind < 1.5 {
                // 1: Concentric Zen Rings
                let pulse = 1.0 + sin(self.time * 1.8) * 0.05
                sdf.circle(c.x, c.y, s * 0.40 * pulse)
                sdf.stroke(vec4(self.color_a.rgb, 0.35), 2.4)
                sdf.circle(c.x, c.y, s * 0.28 * pulse)
                sdf.stroke(vec4(self.color_a.rgb, 0.65), 2.6)
                sdf.circle(c.x, c.y, s * 0.14 * pulse)
                sdf.fill(self.color_b)
                return sdf.result
            } else if self.kind < 2.5 {
                // 2: 3x3 Habit Grid Dots (unrolled for GLES portability)
                let step = s * 0.26
                let r = s * 0.085
                sdf.circle(c.x - step, c.y - step, r)
                sdf.fill(self.color_a)
                sdf.circle(c.x, c.y - step, r)
                sdf.fill(mix(self.color_a, self.color_b, 0.25))
                sdf.circle(c.x + step, c.y - step, r)
                sdf.fill(mix(self.color_a, self.color_b, 0.5))
                sdf.circle(c.x - step, c.y, r)
                sdf.fill(mix(self.color_a, self.color_b, 0.25))
                sdf.circle(c.x, c.y, r)
                sdf.fill(mix(self.color_a, self.color_b, 0.5))
                sdf.circle(c.x + step, c.y, r)
                sdf.fill(mix(self.color_a, self.color_b, 0.75))
                sdf.circle(c.x - step, c.y + step, r)
                sdf.fill(mix(self.color_a, self.color_b, 0.5))
                sdf.circle(c.x, c.y + step, r)
                sdf.fill(mix(self.color_a, self.color_b, 0.75))
                sdf.circle(c.x + step, c.y + step, r)
                sdf.fill(self.color_b)
                return sdf.result
            } else if self.kind < 3.5 {
                // 3: 3 Ascending Ledger Bars
                let bw = s * 0.18
                let gap = s * 0.08
                let base_y = c.y + s * 0.34
                let h1 = s * 0.26
                let h2 = s * 0.44
                let h3 = s * 0.64
                sdf.box(c.x - bw * 1.5 - gap, base_y - h1, bw, h1, 2.0)
                sdf.fill(self.color_a)
                sdf.box(c.x - bw * 0.5, base_y - h2, bw, h2, 2.0)
                sdf.fill(mix(self.color_a, self.color_b, 0.5))
                sdf.box(c.x + bw * 0.5 + gap, base_y - h3, bw, h3, 2.0)
                sdf.fill(self.color_b)
                return sdf.result
            } else if self.kind < 4.5 {
                // 4: Focus Pulse Ring
                sdf.circle(c.x, c.y, s * 0.34)
                sdf.stroke(mix(self.color_a, self.color_b, clamp(u.x * 0.5 + 0.5, 0.0, 1.0)), s * 0.13)
                return sdf.result
            } else if self.kind < 5.5 {
                // 5: 4-Point Sparkle
                let star = pow(max(abs(u.x), 0.0001), 0.55) + pow(max(abs(u.y), 0.0001), 0.55)
                let a = clamp((0.85 - star) * 6.0, 0.0, 1.0)
                let col = mix(self.color_a, self.color_b, clamp(u.y * 0.5 + 0.5, 0.0, 1.0))
                return vec4(col.rgb * a, a)
            } else if self.kind < 6.5 {
                // 6: Microphone Glyph
                let mw = s * 0.26
                let mh = s * 0.44
                sdf.box(c.x - mw * 0.5, c.y - s * 0.36, mw, mh, mw * 0.25)
                sdf.fill(self.color_a)
                sdf.box(c.x - s * 0.22, c.y - s * 0.04, s * 0.44, s * 0.24, s * 0.10)
                sdf.stroke(self.color_a, 2.2)
                sdf.box(c.x - 1.2, c.y + s * 0.20, 2.4, s * 0.16, 0.6)
                sdf.fill(self.color_a)
                sdf.box(c.x - s * 0.16, c.y + s * 0.34, s * 0.32, 2.4, 0.6)
                sdf.fill(self.color_a)
                return sdf.result
            } else if self.kind < 7.5 {
                // 7: Crisp Upward Launch / Publish Arrow
                sdf.box(c.x - s * 0.09, c.y - s * 0.06, s * 0.18, s * 0.38, 1.8)
                sdf.fill(self.color_a)
                sdf.box(c.x - s * 0.32, c.y + s * 0.26, s * 0.64, s * 0.11, 1.5)
                sdf.fill(self.color_b)
                sdf.move_to(c.x - s * 0.32, c.y - s * 0.02)
                sdf.line_to(c.x, c.y - s * 0.38)
                sdf.line_to(c.x + s * 0.32, c.y - s * 0.02)
                sdf.close_path()
                sdf.fill(self.color_a)
                return sdf.result
            } else if self.kind < 8.5 {
                // 8: Home House (boxes first, triangle roof last so has_clip stays clean)
                sdf.box(c.x - s * 0.26, c.y - s * 0.06, s * 0.52, s * 0.38, 2.0)
                sdf.fill(self.color_a)
                sdf.box(c.x - s * 0.08, c.y + s * 0.08, s * 0.16, s * 0.24, 1.0)
                sdf.fill(vec4(1.0, 1.0, 1.0, 0.92))
                sdf.move_to(c.x - s * 0.34, c.y - s * 0.02)
                sdf.line_to(c.x, c.y - s * 0.36)
                sdf.line_to(c.x + s * 0.34, c.y - s * 0.02)
                sdf.close_path()
                sdf.fill(self.color_a)
                return sdf.result
            } else {
                // 9: QR Share Grid
                let b = s * 0.24
                sdf.box(c.x - s * 0.32, c.y - s * 0.32, b, b, 1.5)
                sdf.stroke(self.color_a, 2.4)
                sdf.box(c.x + s * 0.08, c.y - s * 0.32, b, b, 1.5)
                sdf.stroke(self.color_a, 2.4)
                sdf.box(c.x - s * 0.32, c.y + s * 0.08, b, b, 1.5)
                sdf.stroke(self.color_a, 2.4)
                sdf.box(c.x + s * 0.10, c.y + s * 0.10, b * 0.8, b * 0.8, 1.5)
                sdf.fill(self.color_b)
                return sdf.result
            }
        }
    }

    mod.widgets.StudioAppViewBase = #(StudioAppView::register_widget(vm))
    mod.widgets.StudioAppView = set_type_default() do mod.widgets.StudioAppViewBase {
        width: Fill
        height: Fill
        d +: {}
        aurora +: {}
        card +: {}
        pill +: {}
        icon +: {}
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BottomTab {
    Create,
    MyWork,
    Publish,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Screen {
    Home,
    MyWork,
    Workspace { project_id: String },
    PublishOverview,
}

#[derive(Clone, Debug)]
enum HitAction {
    Tab(BottomTab),
    FilterCategory(TemplateCategory),
    HeroSpeak,
    HeroTypeIdea,
    OpenTemplate(&'static str),
    OpenProject(String),
    LaunchInstalled(String),
    BackToHome,
    SetStage(ProjectStage),
    SelectStyle(StylePreset),
    FocusIdeaInput,
    FinishIdeaEdit,
    IdeaSpeak,
    IdeaStopVoice,
    IdeaCancelVoice,
    BuildFromIdea,
    RollbackVersion,
    TogglePreviewFocus,
    AddPreviewWater(u32),
    FullScreenPreview,
    PolishChip(&'static str),
    RefineSpeak,
    RefineStopVoice,
    RefineCancelVoice,
    ToggleCodeDrawer,
    OpenAssistant,
    InstallToHome,
    ShareQrPack,
    PublishToAppHub,
    DeleteProject(String),
    DismissToast,
}

#[derive(Script, ScriptHook, Widget)]
pub struct StudioAppView {
    #[uid]
    uid: WidgetUid,
    #[source]
    source: ScriptObjectRef,
    #[walk]
    walk: Walk,
    #[layout]
    layout: Layout,
    #[live]
    d: ShellDraw,
    #[live]
    tokens: ShellTokens,
    #[redraw]
    #[live]
    aurora: DrawStudioAurora,
    #[live]
    card: DrawStudioCard,
    #[live]
    pill: DrawStudioGradPill,
    #[live]
    icon: DrawStudioIcon,
    #[redraw]
    #[rust]
    area: Area,
    #[rust]
    initialized: bool,
    #[rust]
    screen: Screen,
    #[rust]
    category: TemplateCategory,
    #[rust]
    projects: Vec<StudioProject>,
    #[rust]
    idea_draft: String,
    #[rust]
    idea_style: StylePreset,
    #[rust]
    editing_idea: bool,
    #[rust]
    code_drawer_open: bool,
    #[rust]
    preview_focus_orb: bool,
    #[rust]
    preview_ml: u32,
    #[rust]
    preview_step: u32,
    #[rust]
    scroll_y: f64,
    #[rust]
    max_scroll: f64,
    #[rust]
    viewport: Rect,
    #[rust]
    hits: Vec<(Rect, HitAction)>,
    #[rust]
    toast: Option<(String, bool, Instant)>,
    #[rust]
    anim_timer: Timer,
    #[rust]
    started_at: Option<Instant>,
    #[rust]
    touch_start: Option<(u64, Vec2d, f64, bool)>,
    #[rust]
    mouse_down: Option<(Vec2d, f64, bool)>,
}

impl Default for Screen {
    fn default() -> Self {
        Screen::Home
    }
}

impl Default for TemplateCategory {
    fn default() -> Self {
        TemplateCategory::All
    }
}

impl Default for StylePreset {
    fn default() -> Self {
        StylePreset::LiquidOrb
    }
}

impl StudioAppView {
    fn ensure_init(&mut self, cx: &mut Cx) {
        if self.initialized {
            return;
        }
        self.initialized = true;
        self.started_at = Some(Instant::now());
        self.preview_focus_orb = true;
        self.preview_ml = 2250;
        self.preview_step = 0;
        self.idea_style = StylePreset::LiquidOrb;
        self.projects = store::load_all_projects();
        // Seed two flagship sample projects if completely empty so My Work opens balanced and rich.
        if self.projects.is_empty() {
            for (tpl_id, score, status) in [
                ("auraflow", 99u8, "Published on App Hub · Ready to remix"),
                ("wanderatlas", 98u8, "Published on App Hub · Ready to remix"),
            ] {
                if let Ok(mut proj) = store::create_from_template(tpl_id) {
                    proj.stage = ProjectStage::Develop;
                    proj.ux_score = score;
                    proj.last_status = status.to_string();
                    let _ = store::save_project(&proj);
                    self.projects.push(proj);
                }
            }
        }
        if self.anim_timer.is_empty() {
            // Smooth 30fps ambient shader motion (low power, fluid GPU orb & waveform).
            self.anim_timer = cx.start_interval(0.033);
        }
    }

    fn time_secs(&self) -> f32 {
        self.started_at
            .map(|t| t.elapsed().as_secs_f32())
            .unwrap_or(0.0)
    }

    fn show_toast(&mut self, text: impl Into<String>, is_error: bool) {
        self.toast = Some((text.into(), is_error, Instant::now()));
    }

    fn current_project(&self) -> Option<&StudioProject> {
        if let Screen::Workspace { project_id } = &self.screen {
            self.projects.iter().find(|p| p.id == *project_id)
        } else {
            None
        }
    }

    fn current_project_mut(&mut self) -> Option<&mut StudioProject> {
        if let Screen::Workspace { project_id } = &self.screen {
            let id = project_id.clone();
            self.projects.iter_mut().find(|p| p.id == id)
        } else {
            None
        }
    }

    fn draw_card_box(
        &mut self,
        cx: &mut Cx2d,
        r: Rect,
        radius: f32,
        fill: Vec4f,
        border: Vec4f,
        selected: bool,
    ) {
        self.card.color = fill;
        self.card.border_color = border;
        self.card.border_width = 1.0;
        self.card.radius = radius;
        self.card.selected = if selected { 1.0 } else { 0.0 };
        self.card.draw_abs(cx, r);
    }

    fn draw_grad_pill(
        &mut self,
        cx: &mut Cx2d,
        r: Rect,
        radius: f32,
        a: Vec4f,
        b: Vec4f,
    ) {
        self.pill.color_a = a;
        self.pill.color_b = b;
        self.pill.radius = radius;
        self.pill.draw_abs(cx, r);
    }

    fn draw_icon_glyph(
        &mut self,
        cx: &mut Cx2d,
        r: Rect,
        kind: f32,
        a: Vec4f,
        b: Vec4f,
        t: f32,
    ) {
        self.icon.color_a = a;
        self.icon.color_b = b;
        self.icon.kind = kind;
        self.icon.time = t;
        self.icon.draw_abs(cx, r);
    }

    fn push_hit(&mut self, r: Rect, action: HitAction) {
        self.hits.push((r, action));
    }

    fn draw_all(&mut self, cx: &mut Cx2d, screen: Rect) {
        self.hits.clear();
        self.viewport = screen;
        let tok = self.d.tokens(self.tokens);
        let t = self.time_secs();

        // Soft cool-alabaster luminous canvas matching Screen 1–4 mockups (#F3F6FB).
        let canvas = rgb(0xF3, 0xF6, 0xFB);
        self.d.solid(cx, screen, canvas);

        let dev_banner_h = if crate::dev_mode::status().is_some() {
            34.0
        } else {
            0.0
        };
        let insets = cx.display_context.safe_area_insets;
        let phone_portrait = screen.size.y > 700.0 && screen.size.x < 600.0;
        let keyboard_open = insets.bottom > 120.0;
        let safe_top = insets.top.max(if phone_portrait { 36.0 } else { 10.0 }) + 2.0;
        let safe_bottom = insets.bottom.max(if phone_portrait { 18.0 } else { 8.0 }) + dev_banner_h + 6.0;
        let pad = 16.0;
        let content_w = (screen.size.x - pad * 2.0).min(620.0).max(260.0);
        let left = screen.pos.x + (screen.size.x - content_w) * 0.5;

        match self.screen.clone() {
            Screen::Home => {
                let nav_h = 58.0;
                let scroll_bottom = screen.pos.y + screen.size.y - safe_bottom - nav_h - 14.0;
                let end_y = self.draw_home_screen(
                    cx,
                    left,
                    screen.pos.y + safe_top - self.scroll_y,
                    content_w,
                    t,
                    &tok,
                );
                let content_h = (end_y - (screen.pos.y + safe_top - self.scroll_y)).max(0.0);
                let visible_h = (scroll_bottom - (screen.pos.y + safe_top)).max(1.0);
                self.max_scroll = (content_h - visible_h).max(0.0);
                self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll);

                // Solid canvas dock backdrop so scrolled content never peeks behind the floating pill.
                let nav_y = screen.pos.y + screen.size.y - safe_bottom - nav_h;
                self.d.solid(
                    cx,
                    rect(screen.pos.x, nav_y - 10.0, screen.size.x, screen.size.y - (nav_y - screen.pos.y) + 10.0),
                    canvas,
                );
                self.draw_bottom_nav(
                    cx,
                    left,
                    nav_y,
                    content_w,
                    nav_h,
                    BottomTab::Create,
                    t,
                );
            }
            Screen::MyWork => {
                let nav_h = 58.0;
                let scroll_bottom = screen.pos.y + screen.size.y - safe_bottom - nav_h - 14.0;
                let end_y = self.draw_my_work_screen(
                    cx,
                    left,
                    screen.pos.y + safe_top - self.scroll_y,
                    content_w,
                    t,
                    &tok,
                );
                let content_h = (end_y - (screen.pos.y + safe_top - self.scroll_y)).max(0.0);
                let visible_h = (scroll_bottom - (screen.pos.y + safe_top)).max(1.0);
                self.max_scroll = (content_h - visible_h).max(0.0);
                self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll);

                let nav_y = screen.pos.y + screen.size.y - safe_bottom - nav_h;
                self.d.solid(
                    cx,
                    rect(screen.pos.x, nav_y - 10.0, screen.size.x, screen.size.y - (nav_y - screen.pos.y) + 10.0),
                    canvas,
                );
                self.draw_bottom_nav(
                    cx,
                    left,
                    nav_y,
                    content_w,
                    nav_h,
                    BottomTab::MyWork,
                    t,
                );
            }
            Screen::PublishOverview => {
                let nav_h = 58.0;
                let scroll_bottom = screen.pos.y + screen.size.y - safe_bottom - nav_h - 14.0;
                let end_y = self.draw_publish_overview(
                    cx,
                    left,
                    screen.pos.y + safe_top - self.scroll_y,
                    content_w,
                    t,
                    &tok,
                );
                let content_h = (end_y - (screen.pos.y + safe_top - self.scroll_y)).max(0.0);
                let visible_h = (scroll_bottom - (screen.pos.y + safe_top)).max(1.0);
                self.max_scroll = (content_h - visible_h).max(0.0);
                self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll);

                let nav_y = screen.pos.y + screen.size.y - safe_bottom - nav_h;
                self.d.solid(
                    cx,
                    rect(screen.pos.x, nav_y - 10.0, screen.size.x, screen.size.y - (nav_y - screen.pos.y) + 10.0),
                    canvas,
                );
                self.draw_bottom_nav(
                    cx,
                    left,
                    nav_y,
                    content_w,
                    nav_h,
                    BottomTab::Publish,
                    t,
                );
            }
            Screen::Workspace { project_id } => {
                let Some(project) = self.projects.iter().find(|p| p.id == project_id).cloned()
                else {
                    self.screen = Screen::Home;
                    return;
                };
                let dock_h = match project.stage {
                    ProjectStage::Idea => 68.0,
                    ProjectStage::Develop => 74.0,
                    ProjectStage::Publish | ProjectStage::Live => 12.0,
                };
                let scroll_bottom = screen.pos.y + screen.size.y - safe_bottom - dock_h - 10.0;
                let end_y = match project.stage {
                    ProjectStage::Idea => self.draw_ideaing_screen(
                        cx,
                        &project,
                        left,
                        screen.pos.y + safe_top - self.scroll_y,
                        content_w,
                        t,
                        &tok,
                    ),
                    ProjectStage::Develop => self.draw_developing_screen(
                        cx,
                        &project,
                        left,
                        screen.pos.y + safe_top - self.scroll_y,
                        content_w,
                        t,
                        &tok,
                    ),
                    ProjectStage::Publish | ProjectStage::Live => self.draw_publishing_screen(
                        cx,
                        &project,
                        left,
                        screen.pos.y + safe_top - self.scroll_y,
                        content_w,
                        t,
                        &tok,
                    ),
                };
                let content_h = (end_y - (screen.pos.y + safe_top - self.scroll_y)).max(0.0);
                let visible_h = (scroll_bottom - (screen.pos.y + safe_top)).max(1.0);
                self.max_scroll = (content_h - visible_h).max(0.0);
                self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll);

                // Fixed bottom action docks matching Screens 2 & 3 mockups.
                // When the soft keyboard is up during Ideaing, omit the floating CTA so it never
                // overlaps the visual style cards; users tap Done inside the Idea card first.
                match project.stage {
                    ProjectStage::Idea if !keyboard_open => {
                        let cta_y = screen.pos.y + screen.size.y - safe_bottom - 54.0;
                        self.d.solid(
                            cx,
                            rect(screen.pos.x, cta_y - 10.0, screen.size.x, screen.size.y - (cta_y - screen.pos.y) + 10.0),
                            canvas,
                        );
                        let cta_r = rect(left, cta_y, content_w, 54.0);
                        self.draw_grad_pill(
                            cx,
                            cta_r,
                            27.0,
                            rgb(0x0E, 0xA5, 0xE9),
                            rgb(0x25, 0x63, 0xEB),
                        );
                        self.d.label(
                            cx,
                            cta_r,
                            true,
                            16.0,
                            rgb(0xFF, 0xFF, 0xFF),
                            HAlign::Center,
                            "Build This App  \u{2192}",
                        );
                        self.push_hit(cta_r, HitAction::BuildFromIdea);
                    }
                    ProjectStage::Idea => {}
                    ProjectStage::Develop => {
                        let dock_y = screen.pos.y + screen.size.y - safe_bottom - 66.0;
                        self.d.solid(
                            cx,
                            rect(screen.pos.x, dock_y - 10.0, screen.size.x, screen.size.y - (dock_y - screen.pos.y) + 10.0),
                            canvas,
                        );
                        self.draw_voice_refine_dock(
                            cx,
                            &project,
                            left,
                            dock_y,
                            content_w,
                            66.0,
                            t,
                        );
                    }
                    ProjectStage::Publish | ProjectStage::Live => {}
                }
            }
        }

        // Transient status/error toast at top center.
        if let Some((text, is_error, since)) = self.toast.clone() {
            if since.elapsed().as_secs() >= 5 {
                self.toast = None;
            } else {
                let toast_r = rect(left + 6.0, screen.pos.y + safe_top + 4.0, content_w - 12.0, 42.0);
                let bg = if is_error {
                    alpha(rgb(0x7F, 0x1D, 0x1D), 0.95)
                } else {
                    alpha(rgb(0x0F, 0x17, 0x2A), 0.94)
                };
                self.d.rounded(cx, toast_r, 21.0, bg);
                self.d.label_elided(
                    cx,
                    rect(toast_r.pos.x + 16.0, toast_r.pos.y, toast_r.size.x - 32.0, toast_r.size.y),
                    true,
                    13.0,
                    rgb(0xF8, 0xFA, 0xFC),
                    HAlign::Center,
                    &text,
                );
                self.push_hit(toast_r, HitAction::DismissToast);
            }
        }
    }

    // ------------------------------------------------------------------
    // Screen 1: Create Home (Aurora Hero + My Work + Starter Templates)
    // ------------------------------------------------------------------
    fn draw_home_screen(
        &mut self,
        cx: &mut Cx2d,
        x: f64,
        mut y: f64,
        w: f64,
        t: f32,
        _tok: &ShellTokens,
    ) -> f64 {
        let ink = rgb(0x0F, 0x17, 0x2A);
        let muted = rgb(0x64, 0x74, 0x8B);
        let white = rgb(0xFF, 0xFF, 0xFF);
        let border = rgb(0xE2, 0xE8, 0xF0);
        let blue = rgb(0x02, 0x84, 0xC7);

        // Header: "Studio" + frosted "Creator" pill
        self.d.label(cx, rect(x, y, 160.0, 38.0), true, 28.0, ink, HAlign::Left, "Studio");
        let badge_w = 82.0;
        let badge_r = rect(x + w - badge_w, y + 4.0, badge_w, 30.0);
        self.draw_card_box(cx, badge_r, 15.0, alpha(white, 0.92), border, false);
        self.d.label(cx, badge_r, true, 12.5, rgb(0x33, 0x41, 0x55), HAlign::Center, "Creator");
        y += 48.0;

        // Living Aurora Hero Card ("Turn any idea into a real app")
        let hero_h = 196.0;
        let hero_r = rect(x, y, w, hero_h);
        self.aurora.color_a = rgb(0x0D, 0x14, 0x2E);
        self.aurora.color_b = rgb(0x2D, 0x1B, 0x5B);
        self.aurora.orb_a = rgb(0x4E, 0xE6, 0xFF);
        self.aurora.orb_b = rgb(0xA8, 0x55, 0xF7);
        self.aurora.radius = 26.0;
        self.aurora.time = t;
        self.aurora.mode = 0.0;
        self.aurora.draw_abs(cx, hero_r);

        let text_w = (w * 0.62).max(170.0);
        self.d.label(
            cx,
            rect(x + 20.0, y + 20.0, text_w, 16.0),
            true,
            10.5,
            rgb(0x94, 0xA3, 0xB8),
            HAlign::Left,
            "SPEAK OR TYPE AN IDEA",
        );
        self.d.label(
            cx,
            rect(x + 20.0, y + 40.0, text_w, 32.0),
            true,
            23.0,
            white,
            HAlign::Left,
            "Turn any idea",
        );
        self.d.label(
            cx,
            rect(x + 20.0, y + 70.0, text_w, 32.0),
            true,
            23.0,
            white,
            HAlign::Left,
            "into a real app",
        );

        let btn_y = y + hero_h - 56.0;
        let speak_w = 148.0;
        let speak_r = rect(x + 20.0, btn_y, speak_w, 40.0);
        self.draw_grad_pill(cx, speak_r, 20.0, rgb(0xA5, 0xF3, 0xFC), rgb(0x67, 0xE8, 0xF9));
        self.draw_icon_glyph(
            cx,
            rect(speak_r.pos.x + 12.0, speak_r.pos.y + 8.0, 24.0, 24.0),
            6.0,
            rgb(0x0F, 0x17, 0x2A),
            rgb(0x02, 0x84, 0xC7),
            t,
        );
        self.d.label(
            cx,
            rect(speak_r.pos.x + 36.0, speak_r.pos.y, speak_w - 44.0, 40.0),
            true,
            13.5,
            ink,
            HAlign::Left,
            "Tap & Speak",
        );
        self.push_hit(speak_r, HitAction::HeroSpeak);

        let type_w = 104.0;
        let type_r = rect(speak_r.pos.x + speak_w + 10.0, btn_y, type_w, 40.0);
        self.draw_card_box(
            cx,
            type_r,
            20.0,
            alpha(white, 0.16),
            alpha(white, 0.34),
            false,
        );
        self.d.label(cx, type_r, true, 13.0, white, HAlign::Center, "Type Idea");
        self.push_hit(type_r, HitAction::HeroTypeIdea);

        y += hero_h + 22.0;

        // MY WORK Section
        self.d.label(cx, rect(x, y, 160.0, 20.0), true, 12.0, muted, HAlign::Left, "MY WORK");
        let see_r = rect(x + w - 70.0, y - 4.0, 70.0, 28.0);
        self.d.label(cx, see_r, true, 13.5, blue, HAlign::Right, "See all");
        self.push_hit(see_r, HitAction::Tab(BottomTab::MyWork));
        y += 26.0;

        let card_gap = 10.0;
        let work_w = (w - card_gap) * 0.5;
        let work_h = 122.0;
        let shown_projects: Vec<StudioProject> = self.projects.iter().take(2).cloned().collect();
        for (i, proj) in shown_projects.iter().enumerate() {
            let cx_x = x + (i as f64) * (work_w + card_gap);
            let cr = rect(cx_x, y, work_w, work_h);
            self.draw_card_box(cx, cr, 20.0, white, border, false);

            // Miniature glowing icon tile
            let icon_box = rect(cx_x + 12.0, y + 14.0, 46.0, 46.0);
            self.draw_card_box(cx, icon_box, 14.0, rgb(0xF1, 0xF5, 0xF9), border, false);
            self.draw_icon_glyph(
                cx,
                rect(icon_box.pos.x + 5.0, icon_box.pos.y + 5.0, 36.0, 36.0),
                proj.icon.shader_id(),
                rgb(0x38, 0xBD, 0xF8),
                rgb(0x81, 0x8C, 0xF8),
                t,
            );

            let tx = icon_box.pos.x + 54.0;
            let tw = (cx_x + work_w - tx - 10.0).max(40.0);
            self.d.label_elided(cx, rect(tx, y + 12.0, tw, 22.0), true, 15.0, ink, HAlign::Left, &proj.title);

            let (pill_bg, pill_fg, pill_txt) = if proj.installed || proj.stage == ProjectStage::Live {
                (rgb(0xDC, 0xFC, 0xE7), rgb(0x15, 0x80, 0x3D), format!("Live \u{00b7} {}/100", proj.ux_score))
            } else {
                (rgb(0xE0, 0xF2, 0xFE), rgb(0x03, 0x69, 0xA1), format!("{} \u{00b7} v{}", proj.stage.badge(), proj.version))
            };
            let pr = rect(tx, y + 36.0, tw.min(108.0), 20.0);
            self.d.rounded(cx, pr, 10.0, pill_bg);
            self.d.label_elided(cx, rect(pr.pos.x + 6.0, pr.pos.y, pr.size.x - 12.0, 20.0), true, 10.5, pill_fg, HAlign::Center, &pill_txt);

            let sub = format!("v{} \u{00b7} {}", proj.version, store::relative_time(proj.updated_at));
            self.d.label_elided(cx, rect(cx_x + 12.0, y + 68.0, work_w - 24.0, 18.0), false, 11.5, muted, HAlign::Left, &sub);

            let open_r = rect(cx_x + 12.0, y + work_h - 32.0, 68.0, 24.0);
            self.draw_card_box(cx, open_r, 12.0, rgb(0xF0, 0xF9, 0xFF), rgb(0x7D, 0xD3, 0xFC), false);
            self.d.label(
                cx,
                open_r,
                true,
                11.5,
                blue,
                HAlign::Center,
                if proj.installed { "Open" } else { "Edit" },
            );
            if proj.installed {
                self.push_hit(open_r, HitAction::LaunchInstalled(proj.app_id.clone()));
            }
            self.push_hit(cr, HitAction::OpenProject(proj.id.clone()));
        }
        // Keep a balanced 2-card row when only 1 project exists by showing a frosted "+ New App" card.
        if shown_projects.len() == 1 {
            let cx_x = x + work_w + card_gap;
            let cr = rect(cx_x, y, work_w, work_h);
            self.draw_card_box(cx, cr, 20.0, rgb(0xF8, 0xFA, 0xFC), rgb(0xCB, 0xD5, 0xE1), false);
            let icon_box = rect(cx_x + 12.0, y + 14.0, 46.0, 46.0);
            self.draw_card_box(cx, icon_box, 14.0, rgb(0xE0, 0xF2, 0xFE), alpha(blue, 0.25), false);
            self.draw_icon_glyph(
                cx,
                rect(icon_box.pos.x + 8.0, icon_box.pos.y + 8.0, 30.0, 30.0),
                5.0,
                rgb(0x02, 0x84, 0xC7),
                rgb(0x63, 0x66, 0xF1),
                t,
            );
            let tx = icon_box.pos.x + 54.0;
            let tw = (cx_x + work_w - tx - 10.0).max(40.0);
            self.d.label_elided(cx, rect(tx, y + 14.0, tw, 22.0), true, 15.0, ink, HAlign::Left, "New App");
            self.d.label_elided(cx, rect(tx, y + 36.0, tw, 18.0), false, 11.5, muted, HAlign::Left, "From idea");
            self.d.label_elided(cx, rect(cx_x + 12.0, y + 68.0, work_w - 24.0, 18.0), false, 11.5, muted, HAlign::Left, "Speak or type");
            let new_btn = rect(cx_x + 12.0, y + work_h - 32.0, 74.0, 24.0);
            self.draw_grad_pill(cx, new_btn, 12.0, rgb(0x0E, 0xA5, 0xE9), rgb(0x25, 0x63, 0xEB));
            self.d.label(cx, new_btn, true, 11.5, white, HAlign::Center, "+ Start");
            self.push_hit(cr, HitAction::HeroTypeIdea);
        }
        y += work_h + 18.0;

        // TEMPLATES Section + Filter Pills
        self.d.label(cx, rect(x, y, w, 20.0), true, 12.0, muted, HAlign::Left, "TEMPLATES");
        y += 26.0;

        let mut fx = x;
        for &cat in TemplateCategory::FILTERS {
            let active = self.category == cat;
            let fw = self.d.measure(cx, true, 12.0, cat.label()) + 20.0;
            if fx + fw > x + w + 2.0 {
                break;
            }
            let fr = rect(fx, y, fw, 30.0);
            if active {
                self.d.rounded(cx, fr, 15.0, ink);
                self.d.label(cx, fr, true, 12.0, white, HAlign::Center, cat.label());
            } else {
                self.draw_card_box(cx, fr, 15.0, white, border, false);
                self.d.label(cx, fr, true, 12.0, rgb(0x33, 0x41, 0x55), HAlign::Center, cat.label());
            }
            self.push_hit(fr, HitAction::FilterCategory(cat));
            fx += fw + 6.0;
        }
        y += 40.0;

        // 2xN Pastel Template Cards Grid
        let filtered: Vec<&'static templates::StudioTemplate> = TEMPLATES
            .iter()
            .filter(|tpl| self.category == TemplateCategory::All || tpl.category == self.category)
            .collect();
        let tpl_w = (w - card_gap) * 0.5;
        let tpl_h = 92.0;
        for (idx, tpl) in filtered.iter().enumerate() {
            let col = idx % 2;
            let row = idx / 2;
            let tx = x + (col as f64) * (tpl_w + card_gap);
            let ty = y + (row as f64) * (tpl_h + card_gap);
            let tr = rect(tx, ty, tpl_w, tpl_h);
            let tint = rgb(tpl.tint_rgb.0, tpl.tint_rgb.1, tpl.tint_rgb.2);
            self.draw_card_box(cx, tr, 20.0, tint, alpha(ink, 0.08), false);

            self.draw_icon_glyph(
                cx,
                rect(tx + 12.0, ty + 22.0, 48.0, 48.0),
                tpl.icon.shader_id(),
                rgb(tpl.accent_a.0, tpl.accent_a.1, tpl.accent_a.2),
                rgb(tpl.accent_b.0, tpl.accent_b.1, tpl.accent_b.2),
                t,
            );

            let lx = tx + 66.0;
            let lw = (tpl_w - 76.0).max(40.0);
            self.d.label_elided(cx, rect(lx, ty + 18.0, lw, 22.0), true, 14.5, ink, HAlign::Left, tpl.name);
            let tag_w = (self.d.measure(cx, true, 10.5, tpl.tag) + 14.0).min(lw);
            let tag_r = rect(lx, ty + 46.0, tag_w, 22.0);
            self.d.rounded(cx, tag_r, 11.0, alpha(white, 0.88));
            self.d.label(cx, tag_r, true, 10.5, rgb(0x33, 0x41, 0x55), HAlign::Center, tpl.tag);
            if tpl.hub_app_id.is_some() {
                let rem = lw - tag_w - 4.0;
                if rem >= 38.0 {
                    let hub_w = rem.min(44.0);
                    let hub_r = rect(lx + tag_w + 4.0, ty + 46.0, hub_w, 22.0);
                    self.d.rounded(cx, hub_r, 11.0, rgb(0xDC, 0xFC, 0xE7));
                    self.d.label(cx, hub_r, true, 10.0, rgb(0x15, 0x80, 0x3D), HAlign::Center, "Hub");
                }
            }
            self.push_hit(tr, HitAction::OpenTemplate(tpl.id));
        }
        let rows = filtered.len().div_ceil(2);
        y += (rows as f64) * (tpl_h + card_gap) + 12.0;
        y
    }

    // ------------------------------------------------------------------
    // Tab 2: My Work (Full Project List)
    // ------------------------------------------------------------------
    fn draw_my_work_screen(
        &mut self,
        cx: &mut Cx2d,
        x: f64,
        mut y: f64,
        w: f64,
        t: f32,
        _tok: &ShellTokens,
    ) -> f64 {
        let ink = rgb(0x0F, 0x17, 0x2A);
        let muted = rgb(0x64, 0x74, 0x8B);
        let white = rgb(0xFF, 0xFF, 0xFF);
        let border = rgb(0xE2, 0xE8, 0xF0);
        let blue = rgb(0x02, 0x84, 0xC7);

        self.d.label(cx, rect(x, y, 200.0, 36.0), true, 26.0, ink, HAlign::Left, "My Work");
        let new_r = rect(x + w - 112.0, y + 2.0, 112.0, 34.0);
        self.draw_grad_pill(cx, new_r, 17.0, rgb(0x0E, 0xA5, 0xE9), rgb(0x25, 0x63, 0xEB));
        self.d.label(cx, new_r, true, 13.0, white, HAlign::Center, "+ New App");
        self.push_hit(new_r, HitAction::HeroTypeIdea);
        y += 50.0;

        let projects = self.projects.clone();
        for proj in &projects {
            let cr = rect(x, y, w, 108.0);
            self.draw_card_box(cx, cr, 22.0, white, border, false);

            let ib = rect(x + 14.0, y + 16.0, 56.0, 56.0);
            self.draw_card_box(cx, ib, 16.0, rgb(0xF1, 0xF5, 0xF9), border, false);
            self.draw_icon_glyph(
                cx,
                rect(ib.pos.x + 6.0, ib.pos.y + 6.0, 44.0, 44.0),
                proj.icon.shader_id(),
                rgb(0x38, 0xBD, 0xF8),
                rgb(0x81, 0x8C, 0xF8),
                t,
            );

            let tx = ib.pos.x + 68.0;
            let tw = (w - 96.0).max(80.0);
            self.d.label_elided(cx, rect(tx, y + 14.0, tw - 74.0, 22.0), true, 16.0, ink, HAlign::Left, &proj.title);
            self.d.label_elided(cx, rect(tx, y + 38.0, tw, 18.0), false, 12.5, muted, HAlign::Left, &proj.subtitle);

            let badge = format!("{} \u{00b7} v{} \u{00b7} UX {}/100", proj.stage.badge(), proj.version, proj.ux_score);
            let br = rect(tx, y + 66.0, (tw - 80.0).min(175.0), 24.0);
            self.d.rounded(cx, br, 12.0, rgb(0xDC, 0xFC, 0xE7));
            self.d.label_elided(cx, rect(br.pos.x + 8.0, br.pos.y, br.size.x - 16.0, 24.0), true, 11.0, rgb(0x15, 0x80, 0x3D), HAlign::Center, &badge);

            let open_r = rect(x + w - 82.0, y + 64.0, 68.0, 28.0);
            self.draw_card_box(cx, open_r, 14.0, rgb(0xF0, 0xF9, 0xFF), rgb(0x7D, 0xD3, 0xFC), false);
            self.d.label(cx, open_r, true, 12.0, blue, HAlign::Center, "Open");
            self.push_hit(open_r, HitAction::OpenProject(proj.id.clone()));

            let del_r = rect(x + w - 68.0, y + 12.0, 54.0, 24.0);
            self.d.label(cx, del_r, false, 11.5, muted, HAlign::Right, "Delete");
            self.push_hit(del_r, HitAction::DeleteProject(proj.id.clone()));

            self.push_hit(cr, HitAction::OpenProject(proj.id.clone()));
            y += 120.0;
        }
        y + 16.0
    }

    // ------------------------------------------------------------------
    // Tab 3: Publish Overview (Pick a project to publish)
    // ------------------------------------------------------------------
    fn draw_publish_overview(
        &mut self,
        cx: &mut Cx2d,
        x: f64,
        mut y: f64,
        w: f64,
        t: f32,
        tok: &ShellTokens,
    ) -> f64 {
        if let Some(first) = self.projects.first().cloned() {
            return self.draw_publishing_screen(cx, &first, x, y, w, t, tok);
        }
        let ink = rgb(0x0F, 0x17, 0x2A);
        self.d.label(cx, rect(x, y, w, 36.0), true, 24.0, ink, HAlign::Left, "Publish to App Hub");
        y += 50.0;
        self.d.label(cx, rect(x, y, w, 24.0), false, 14.0, rgb(0x64, 0x74, 0x8B), HAlign::Left, "Create an app first to run Pre-Flight checks and publish.");
        y + 40.0
    }

    // ------------------------------------------------------------------
    // Shared 4-Step Dynamic Stepper (1 Idea · 2 Build · 3 Publish · 4 Live)
    // ------------------------------------------------------------------
    fn draw_stepper(&mut self, cx: &mut Cx2d, x: f64, y: f64, w: f64, active: ProjectStage) -> f64 {
        let white = rgb(0xFF, 0xFF, 0xFF);
        let border = rgb(0xE2, 0xE8, 0xF0);
        let muted = rgb(0x64, 0x74, 0x8B);
        let green_bg = rgb(0xDC, 0xFC, 0xE7);
        let green_fg = rgb(0x15, 0x80, 0x3D);

        let bar_h = 46.0;
        let bar_r = rect(x, y, w, bar_h);
        self.draw_card_box(cx, bar_r, 18.0, white, border, false);

        let steps = [
            (ProjectStage::Idea, "1 Idea"),
            (ProjectStage::Develop, "2 Build"),
            (ProjectStage::Publish, "3 Publish"),
            (ProjectStage::Live, "4 Live"),
        ];
        let cur_idx = active.step_index();
        let pad = 6.0;
        let gap = 6.0;
        let sw = (w - pad * 2.0 - gap * 3.0) / 4.0;
        for (i, (stage, label)) in steps.iter().enumerate() {
            let sr = rect(x + pad + (i as f64) * (sw + gap), y + 6.0, sw, bar_h - 12.0);
            if i == cur_idx {
                self.draw_grad_pill(cx, sr, 14.0, rgb(0x0E, 0xA5, 0xE9), rgb(0x25, 0x63, 0xEB));
                self.d.label(cx, sr, true, 12.0, white, HAlign::Center, label);
            } else if i < cur_idx {
                self.d.rounded(cx, sr, 14.0, green_bg);
                let done_lbl = format!("{label} \u{2713}");
                self.d.label_elided(cx, rect(sr.pos.x + 4.0, sr.pos.y, sr.size.x - 8.0, sr.size.y), true, 11.5, green_fg, HAlign::Center, &done_lbl);
            } else {
                self.d.label(cx, sr, true, 12.0, muted, HAlign::Center, label);
            }
            self.push_hit(sr, HitAction::SetStage(*stage));
        }
        y + bar_h + 16.0
    }

    // ------------------------------------------------------------------
    // Screen 2: Step 1 — Ideaing (Voice Brief + Visual Style Picker)
    // ------------------------------------------------------------------
    fn draw_ideaing_screen(
        &mut self,
        cx: &mut Cx2d,
        project: &StudioProject,
        x: f64,
        mut y: f64,
        w: f64,
        t: f32,
        _tok: &ShellTokens,
    ) -> f64 {
        let ink = rgb(0x0F, 0x17, 0x2A);
        let muted = rgb(0x64, 0x74, 0x8B);
        let white = rgb(0xFF, 0xFF, 0xFF);
        let border = rgb(0xE2, 0xE8, 0xF0);
        let blue = rgb(0x02, 0x84, 0xC7);

        // Top Bar: < Studio | New App
        let back_r = rect(x, y, 88.0, 34.0);
        self.d.label(cx, back_r, true, 15.0, blue, HAlign::Left, "\u{2039} Studio");
        self.push_hit(back_r, HitAction::BackToHome);
        self.d.label(cx, rect(x + 88.0, y, w - 176.0, 34.0), true, 18.0, ink, HAlign::Center, "New App");
        y += 44.0;

        // 4-Step Progress Bar
        y = self.draw_stepper(cx, x, y, w, ProjectStage::Idea);

        // Spoken / Typed Idea Card
        let idea_h = 112.0;
        let idea_r = rect(x, y, w, idea_h);
        self.draw_card_box(cx, idea_r, 22.0, white, border, self.editing_idea);

        let snap = voice_input::snapshot();
        let idea_voice_recording = matches!(
            &snap,
            VoiceSnapshot::Recording { target: VoiceTarget::StudioIdea, .. }
        );
        let idea_voice_busy = matches!(
            &snap,
            VoiceSnapshot::Preparing { target: VoiceTarget::StudioIdea }
                | VoiceSnapshot::Transcribing { target: VoiceTarget::StudioIdea }
        );

        // Left animated voice badge
        let orb_r = rect(x + 14.0, y + 26.0, 56.0, 56.0);
        let ring_bg = if idea_voice_recording {
            rgb(0xFE, 0xE2, 0xE2)
        } else {
            rgb(0xE0, 0xF2, 0xFE)
        };
        self.d.rounded(cx, orb_r, 28.0, ring_bg);
        let wave_level = match &snap {
            VoiceSnapshot::Recording { level, .. } => (*level).max(0.25),
            _ => 0.35 + (t * 2.5).sin().abs() * 0.25,
        };
        let bar_color = if idea_voice_recording {
            rgb(0xEF, 0x44, 0x44)
        } else {
            rgb(0x02, 0x84, 0xC7)
        };
        let weights = [0.45f32, 0.85, 1.0, 0.78, 0.45];
        for (i, w_s) in weights.iter().enumerate() {
            let bh = (8.0 + wave_level * *w_s * 24.0) as f64;
            let bx = orb_r.pos.x + 12.0 + (i as f64) * 7.0;
            self.d.rounded(cx, rect(bx, orb_r.pos.y + (56.0 - bh) * 0.5, 4.0, bh), 2.0, bar_color);
        }

        // Mic re-record / Done button on right
        let mic_r = rect(x + w - 58.0, y + 34.0, 44.0, 40.0);
        if self.editing_idea {
            self.draw_grad_pill(cx, mic_r, 20.0, rgb(0x0E, 0xA5, 0xE9), rgb(0x25, 0x63, 0xEB));
            self.d.label(cx, mic_r, true, 11.5, white, HAlign::Center, "Done");
            self.push_hit(mic_r, HitAction::FinishIdeaEdit);
        } else if idea_voice_recording {
            self.d.rounded(cx, mic_r, 20.0, rgb(0xEF, 0x44, 0x44));
            self.d.label(cx, mic_r, true, 11.0, white, HAlign::Center, "Done");
            self.push_hit(mic_r, HitAction::IdeaStopVoice);
        } else if idea_voice_busy {
            self.d.rounded(cx, mic_r, 20.0, rgb(0xE2, 0xE8, 0xF0));
            self.d.label(cx, mic_r, true, 10.5, ink, HAlign::Center, "\u{2026}");
            self.push_hit(mic_r, HitAction::IdeaCancelVoice);
        } else {
            self.d.rounded(cx, mic_r, 20.0, rgb(0xE0, 0xF2, 0xFE));
            self.draw_icon_glyph(
                cx,
                rect(mic_r.pos.x + 10.0, mic_r.pos.y + 8.0, 24.0, 24.0),
                6.0,
                blue,
                blue,
                t,
            );
            self.push_hit(mic_r, HitAction::IdeaSpeak);
        }

        let tx = x + 82.0;
        let tw = (w - 144.0).max(100.0);
        let eyebrow = if idea_voice_recording {
            "LISTENING \u{00b7} SPEAK YOUR APP IDEA"
        } else if idea_voice_busy {
            "TRANSCRIBING VOICE\u{2026}"
        } else if self.editing_idea {
            "YOUR IDEA \u{00b7} TYPING"
        } else {
            "YOUR IDEA \u{00b7} VOICE OR TEXT"
        };
        self.d.label(cx, rect(tx, y + 14.0, tw, 16.0), true, 10.5, muted, HAlign::Left, eyebrow);

        let display_idea = if !self.idea_draft.is_empty() {
            if self.editing_idea {
                format!("{}|", self.idea_draft)
            } else {
                self.idea_draft.clone()
            }
        } else {
            project.idea.clone()
        };
        // Split cleanly into 3 readable lines inside the card.
        let lines = wrap_lines(&display_idea, 30, 3);
        for (li, line) in lines.iter().enumerate() {
            self.d.label_elided(
                cx,
                rect(tx, y + 36.0 + (li as f64) * 20.0, tw, 20.0),
                false,
                13.5,
                ink,
                HAlign::Left,
                line,
            );
        }
        self.push_hit(rect(tx, y + 10.0, tw, idea_h - 20.0), HitAction::FocusIdeaInput);

        y += idea_h + 22.0;

        // PICK A LOOK — 3 Visual Style Cards
        self.d.label(cx, rect(x, y, w, 20.0), true, 12.5, ink, HAlign::Left, "PICK A LOOK  \u{2728}");
        self.d.label(cx, rect(x, y + 20.0, w, 18.0), false, 12.5, muted, HAlign::Left, "Tap the style you love");
        y += 46.0;

        let gap = 10.0;
        let sw = (w - gap * 2.0) / 3.0;
        let sh = 196.0;
        for (i, &style) in StylePreset::ALL.iter().enumerate() {
            let sx = x + (i as f64) * (sw + gap);
            let sr = rect(sx, y, sw, sh);
            let selected = self.idea_style == style;
            self.draw_card_box(cx, sr, 20.0, white, border, selected);

            let art_r = rect(sx + 8.0, y + 8.0, sw - 16.0, sh - 46.0);
            match style {
                StylePreset::LiquidOrb => {
                    self.aurora.color_a = rgb(0x0C, 0x13, 0x2B);
                    self.aurora.color_b = rgb(0x1E, 0x1A, 0x4A);
                    self.aurora.orb_a = rgb(0x4E, 0xE6, 0xFF);
                    self.aurora.orb_b = rgb(0x81, 0x8C, 0xF8);
                    self.aurora.radius = 14.0;
                    self.aurora.time = t;
                    self.aurora.mode = 1.0;
                    self.aurora.draw_abs(cx, art_r);
                }
                StylePreset::SunsetTide => {
                    self.aurora.color_a = rgb(0x3B, 0x1D, 0x5E);
                    self.aurora.color_b = rgb(0xE0, 0x7A, 0x8B);
                    self.aurora.orb_a = rgb(0xFD, 0xE6, 0x8A);
                    self.aurora.orb_b = rgb(0x38, 0xBD, 0xF8);
                    self.aurora.radius = 14.0;
                    self.aurora.time = t;
                    self.aurora.mode = 2.0;
                    self.aurora.draw_abs(cx, art_r);
                }
                StylePreset::MinimalInk => {
                    self.draw_card_box(cx, art_r, 14.0, rgb(0xF8, 0xFA, 0xFC), border, false);
                    self.d.label(cx, rect(art_r.pos.x, art_r.pos.y + 16.0, art_r.size.x, 18.0), true, 11.5, ink, HAlign::Center, "Daily Goal");
                    self.draw_icon_glyph(
                        cx,
                        rect(art_r.pos.x + (art_r.size.x - 56.0) * 0.5, art_r.pos.y + 44.0, 56.0, 56.0),
                        4.0,
                        rgb(0x38, 0xBD, 0xF8),
                        rgb(0x63, 0x66, 0xF1),
                        t,
                    );
                    self.d.label(cx, rect(art_r.pos.x, art_r.pos.y + 62.0, art_r.size.x, 20.0), true, 13.0, ink, HAlign::Center, "1.8L");
                }
            }

            if selected {
                let ck = rect(art_r.pos.x + art_r.size.x - 24.0, art_r.pos.y + 6.0, 18.0, 18.0);
                self.d.rounded(cx, ck, 9.0, rgb(0x0E, 0xA5, 0xE9));
                self.d.label(cx, ck, true, 10.5, white, HAlign::Center, "\u{2713}");
            }

            self.d.label(
                cx,
                rect(sx + 4.0, y + sh - 32.0, sw - 8.0, 24.0),
                true,
                12.5,
                ink,
                HAlign::Center,
                style.title(),
            );
            self.push_hit(sr, HitAction::SelectStyle(style));
        }
        y += sh + 22.0;

        // WHAT IT INCLUDES (plain-English capability pills — zero jargon!)
        self.d.label(cx, rect(x, y, w, 20.0), true, 12.0, ink, HAlign::Left, "WHAT IT INCLUDES");
        y += 26.0;
        let chips = [
            ("\u{2713} Offline Ready", rgb(0xDC, 0xFC, 0xE7), rgb(0x15, 0x80, 0x3D)),
            ("\u{2713} Saves Locally", rgb(0xE0, 0xF2, 0xFE), rgb(0x03, 0x69, 0xA1)),
            ("\u{2728} Live GPU Orb", rgb(0xED, 0xE9, 0xFE), rgb(0x6D, 0x28, 0xD9)),
        ];
        let cw = (w - 16.0) / 3.0;
        for (i, (label, bg, fg)) in chips.iter().enumerate() {
            let cr = rect(x + (i as f64) * (cw + 8.0), y, cw, 32.0);
            self.d.rounded(cx, cr, 16.0, *bg);
            self.d.label_elided(cx, rect(cr.pos.x + 6.0, cr.pos.y, cr.size.x - 12.0, 32.0), true, 11.0, *fg, HAlign::Center, label);
        }
        y + 52.0
    }

    // ------------------------------------------------------------------
    // Screen 3: Step 2 — Developing (Live Preview + Tap-to-Refine + Voice Dock)
    // ------------------------------------------------------------------
    fn draw_developing_screen(
        &mut self,
        cx: &mut Cx2d,
        project: &StudioProject,
        x: f64,
        mut y: f64,
        w: f64,
        t: f32,
        _tok: &ShellTokens,
    ) -> f64 {
        let ink = rgb(0x0F, 0x17, 0x2A);
        let muted = rgb(0x64, 0x74, 0x8B);
        let white = rgb(0xFF, 0xFF, 0xFF);
        let border = rgb(0xE2, 0xE8, 0xF0);

        // Top Bar: < Title | UX 96/100 ✓ | v3 ↺
        let back_r = rect(x, y, 150.0, 34.0);
        let title_lbl = format!("\u{2039}  {}", project.title);
        self.d.label_elided(cx, back_r, true, 19.0, ink, HAlign::Left, &title_lbl);
        self.push_hit(back_r, HitAction::BackToHome);

        let ver_w = 56.0;
        let ver_r = rect(x + w - ver_w, y + 3.0, ver_w, 28.0);
        self.draw_card_box(cx, ver_r, 14.0, white, border, false);
        let ver_txt = format!("v{} \u{21ba}", project.version);
        self.d.label(cx, ver_r, true, 12.0, rgb(0x33, 0x41, 0x55), HAlign::Center, &ver_txt);
        self.push_hit(ver_r, HitAction::RollbackVersion);

        let ux_w = 104.0;
        let ux_r = rect(ver_r.pos.x - ux_w - 8.0, y + 3.0, ux_w, 28.0);
        self.d.rounded(cx, ux_r, 14.0, rgb(0xDC, 0xFC, 0xE7));
        let ux_txt = format!("UX {}/100 \u{2713}", project.ux_score);
        self.d.label(cx, ux_r, true, 12.0, rgb(0x15, 0x80, 0x3D), HAlign::Center, &ux_txt);
        y += 42.0;

        // 4-Step Progress Bar
        y = self.draw_stepper(cx, x, y, w, ProjectStage::Develop);

        // Centerpiece: Glowing Live Interactive Preview Frame
        let prev_h = 416.0;
        let prev_r = rect(x + 6.0, y, w - 12.0, prev_h);
        // Subtle outer blue live aura ring
        self.draw_card_box(
            cx,
            rect(prev_r.pos.x - 3.0, prev_r.pos.y - 3.0, prev_r.size.x + 6.0, prev_r.size.y + 6.0),
            30.0,
            alpha(rgb(0x38, 0xBD, 0xF8), 0.16),
            alpha(rgb(0x0E, 0xA5, 0xE9), 0.45),
            false,
        );
        self.draw_card_box(cx, prev_r, 26.0, white, border, false);

        // Full Screen ⤢ CTA inside top-right of preview frame
        let fs_w = 106.0;
        let fs_r = rect(prev_r.pos.x + prev_r.size.x - fs_w - 12.0, prev_r.pos.y + 10.0, fs_w, 26.0);
        self.draw_card_box(cx, fs_r, 13.0, rgb(0xF1, 0xF5, 0xF9), border, false);
        self.d.label(cx, fs_r, true, 11.5, ink, HAlign::Center, "Full Screen \u{2922}");
        self.push_hit(fs_r, HitAction::FullScreenPreview);

        // Inside Preview: Header + Live Orb Card + 3 Pastel Action Cards
        let px = prev_r.pos.x + 16.0;
        let pw = prev_r.size.x - 32.0;
        let mut py = prev_r.pos.y + 42.0;

        let ml = self.preview_ml;
        let step = self.preview_step;
        let pct = ((ml as f64 / 2500.0) * 100.0).round() as u32;
        let (live_pill_txt, orb_val_txt, orb_pct_txt, qa_items): (
            String,
            String,
            String,
            [(&str, &str, u32, Vec4f); 3],
        ) = match project.template_id.as_deref() {
            Some("wanderatlas") => {
                let packed = (6 + step).min(8);
                (
                    format!("{packed}/8 packed"),
                    format!("Kyoto \u{00b7} Day {}", 1 + (step % 4)),
                    "Live FX \u{00b7} 1 USD = \u{00a5}149.8".to_string(),
                    [
                        ("+Stop", "Itinerary", 1, rgb(0xDB, 0xEA, 0xFE)),
                        ("+Pack", "Checklist", 1, rgb(0xCC, 0xFB, 0xF1)),
                        ("FX Sync", "USD\u{2192}JPY", 1, rgb(0xFD, 0xE8, 0xD7)),
                    ],
                )
            }
            Some("skypulse") => {
                let (city, deg, sub) = match step % 3 {
                    1 => ("Tokyo", "17\u{00b0}C", "Clear \u{00b7} H 20\u{00b0} L 11\u{00b0} \u{00b7} UV 5"),
                    2 => ("Paris", "15\u{00b0}C", "Breezy \u{00b7} H 17\u{00b0} L 9\u{00b0} \u{00b7} UV 4"),
                    _ => ("San Fran", "19\u{00b0}C", "Sunny \u{00b7} H 22\u{00b0} L 13\u{00b0} \u{00b7} UV 6"),
                };
                (
                    format!("{city} live"),
                    deg.to_string(),
                    sub.to_string(),
                    [
                        ("19\u{00b0}C", "San Fran", 3, rgb(0xDB, 0xEA, 0xFE)),
                        ("17\u{00b0}C", "Tokyo", 1, rgb(0xCC, 0xFB, 0xF1)),
                        ("15\u{00b0}C", "Paris", 2, rgb(0xFD, 0xE8, 0xD7)),
                    ],
                )
            }
            Some("parislumiere") => {
                let stops = (4 + step).min(6);
                (
                    format!("{stops}/6 stops"),
                    "Le Marais".to_string(),
                    "17\u{00b0}C Dusk \u{00b7} Seine Left Bank".to_string(),
                    [
                        ("+Stop", "Seine Walk", 1, rgb(0xFD, 0xE8, 0xD7)),
                        ("+Save", "Caf\u{00e9}", 1, rgb(0xED, 0xE9, 0xFE)),
                        ("Bonjour", "Phrases", 1, rgb(0xDB, 0xEA, 0xFE)),
                    ],
                )
            }
            Some("pulsewire") => {
                let saved = 2 + step;
                (
                    format!("{saved} saved"),
                    "14 Signals".to_string(),
                    "AI \u{00b7} Rust \u{00b7} Edge Silicon Wire".to_string(),
                    [
                        ("+Save", "Bookmark", 1, rgb(0xE0, 0xE7, 0xFF)),
                        ("AI", "Models", 1, rgb(0xDB, 0xEA, 0xFE)),
                        ("Rust", "Systems", 1, rgb(0xCC, 0xFB, 0xF1)),
                    ],
                )
            }
            _ => (
                format!("{ml} ml live"),
                format!("{ml} ml"),
                format!("{pct}% of goal"),
                [
                    ("+250 ml", "Glass", 250, rgb(0xDB, 0xEA, 0xFE)),
                    ("+500 ml", "Bottle", 500, rgb(0xCC, 0xFB, 0xF1)),
                    ("+150 ml", "Tea", 150, rgb(0xFD, 0xE8, 0xD7)),
                ],
            ),
        };

        self.d.label_elided(cx, rect(px, py, pw - 108.0, 28.0), true, 22.0, ink, HAlign::Left, &project.title);
        let live_r = rect(px + pw - 98.0, py + 2.0, 98.0, 24.0);
        self.d.rounded(cx, live_r, 12.0, rgb(0xDC, 0xFC, 0xE7));
        self.d.label(cx, live_r, true, 11.0, rgb(0x15, 0x80, 0x3D), HAlign::Center, &live_pill_txt);
        py += 36.0;

        let orb_h = 216.0;
        let orb_card_r = rect(px, py, pw, orb_h);
        let (ca, cb, oa) = project.style.hero_colors();
        self.aurora.color_a = vec4(ca[0], ca[1], ca[2], 1.0);
        self.aurora.color_b = vec4(cb[0], cb[1], cb[2], 1.0);
        self.aurora.orb_a = vec4(oa[0], oa[1], oa[2], 1.0);
        self.aurora.orb_b = rgb(0x81, 0x8C, 0xF8);
        self.aurora.radius = 20.0;
        self.aurora.time = t;
        self.aurora.mode = if project.style == StylePreset::SunsetTide { 2.0 } else { 1.0 };
        self.aurora.draw_abs(cx, orb_card_r);

        // Centered metric inside the living orb
        let text_col = if project.style == StylePreset::MinimalInk { ink } else { white };
        self.d.label(cx, rect(px, py + 82.0, pw, 34.0), true, 28.0, text_col, HAlign::Center, &orb_val_txt);
        self.d.label(cx, rect(px, py + 116.0, pw, 20.0), false, 13.5, alpha(text_col, 0.88), HAlign::Center, &orb_pct_txt);

        // Tap-to-Refine selection halo pill
        let sel_label = if self.preview_focus_orb {
            "Selected \u{00b7} Hero Orb"
        } else {
            "Selected \u{00b7} Quick Actions"
        };
        let sel_w = self.d.measure(cx, true, 11.0, sel_label) + 22.0;
        let sel_r = rect(px + pw - sel_w - 8.0, py + orb_h - 32.0, sel_w, 24.0);
        self.d.rounded(cx, sel_r, 12.0, rgb(0xE0, 0xF2, 0xFE));
        self.d.label(cx, sel_r, true, 11.0, rgb(0x03, 0x69, 0xA1), HAlign::Center, sel_label);
        self.push_hit(orb_card_r, HitAction::TogglePreviewFocus);
        py += orb_h + 14.0;

        // 3 Interactive Pastel Quick Action Cards inside Preview
        let qa_gap = 8.0;
        let qa_w = (pw - qa_gap * 2.0) / 3.0;
        for (i, (val, sub, delta, bg)) in qa_items.iter().enumerate() {
            let qr = rect(px + (i as f64) * (qa_w + qa_gap), py, qa_w, 92.0);
            self.draw_card_box(cx, qr, 16.0, *bg, alpha(ink, 0.06), !self.preview_focus_orb);
            self.d.label(cx, rect(qr.pos.x, qr.pos.y + 24.0, qa_w, 24.0), true, 15.5, ink, HAlign::Center, val);
            self.d.label(cx, rect(qr.pos.x, qr.pos.y + 50.0, qa_w, 18.0), false, 12.0, muted, HAlign::Center, sub);
            self.push_hit(qr, HitAction::AddPreviewWater(*delta));
        }

        y += prev_h + 14.0;

        // One-Tap Polish Chips
        let chips = ["More colorful", "Add wave motion", "Bigger text", "Dark mode"];
        let mut cx_chip = x;
        for &chip in &chips {
            let cw = self.d.measure(cx, true, 11.5, chip) + 20.0;
            if cx_chip + cw > x + w {
                break;
            }
            let cr = rect(cx_chip, y, cw, 30.0);
            self.draw_card_box(cx, cr, 15.0, white, border, false);
            self.d.label(cx, cr, true, 11.5, ink, HAlign::Center, chip);
            self.push_hit(cr, HitAction::PolishChip(chip));
            cx_chip += cw + 6.0;
        }
        y += 40.0;

        // Optional collapsible Code Inspector drawer (toggled via </> button in dock)
        if self.code_drawer_open {
            let code_h = 160.0;
            let code_r = rect(x, y, w, code_h);
            self.d.rounded(cx, code_r, 18.0, rgb(0x0F, 0x17, 0x2A));
            self.d.label(cx, rect(x + 14.0, y + 10.0, w - 28.0, 18.0), true, 11.5, rgb(0x38, 0xBD, 0xF8), HAlign::Left, "src/main.splash (read-only preview)");
            let src = store::read_project_source(project);
            for (li, line) in src.lines().take(7).enumerate() {
                self.d.label_elided(
                    cx,
                    rect(x + 14.0, y + 32.0 + (li as f64) * 17.0, w - 28.0, 17.0),
                    false,
                    11.0,
                    rgb(0xE2, 0xE8, 0xF0),
                    HAlign::Left,
                    line,
                );
            }
            y += code_h + 12.0;
        }
        y + 12.0
    }

    // ------------------------------------------------------------------
    // Bottom Frosted-Dark Voice Refine Dock (Step 2: Developing)
    // ------------------------------------------------------------------
    fn draw_voice_refine_dock(
        &mut self,
        cx: &mut Cx2d,
        project: &StudioProject,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        t: f32,
    ) {
        let white = rgb(0xFF, 0xFF, 0xFF);
        let dock_r = rect(x, y, w, h);
        self.draw_card_box(
            cx,
            dock_r,
            30.0,
            alpha(rgb(0x13, 0x1B, 0x2E), 0.96),
            alpha(white, 0.16),
            false,
        );

        let snap = voice_input::snapshot();
        let recording = matches!(
            &snap,
            VoiceSnapshot::Recording { target: VoiceTarget::StudioProjectRefine { .. }, .. }
        );
        let transcribing = matches!(
            &snap,
            VoiceSnapshot::Preparing { target: VoiceTarget::StudioProjectRefine { .. } }
                | VoiceSnapshot::Transcribing { target: VoiceTarget::StudioProjectRefine { .. } }
        );
        let agent_step = crate::system_chat::active_turn_activity();

        // Left glowing Mic button
        let mic_r = rect(x + 10.0, y + 10.0, 46.0, 46.0);
        if recording {
            self.d.rounded(cx, mic_r, 23.0, rgb(0xEF, 0x44, 0x44));
            self.d.label(cx, mic_r, true, 11.5, white, HAlign::Center, "Send");
            self.push_hit(mic_r, HitAction::RefineStopVoice);
        } else {
            self.draw_grad_pill(cx, mic_r, 23.0, rgb(0x38, 0xBD, 0xF8), rgb(0x63, 0x66, 0xF1));
            self.draw_icon_glyph(
                cx,
                rect(mic_r.pos.x + 10.0, mic_r.pos.y + 10.0, 26.0, 26.0),
                6.0,
                white,
                white,
                t,
            );
            self.push_hit(mic_r, HitAction::RefineSpeak);
        }

        // Right Publish -> CTA + </> code drawer toggle
        let pub_w = 96.0;
        let pub_r = rect(x + w - pub_w - 10.0, y + 12.0, pub_w, 42.0);
        self.draw_grad_pill(cx, pub_r, 21.0, rgb(0x0E, 0xA5, 0xE9), rgb(0x25, 0x63, 0xEB));
        self.d.label(cx, pub_r, true, 13.5, white, HAlign::Center, "Publish \u{2192}");
        self.push_hit(pub_r, HitAction::SetStage(ProjectStage::Publish));

        let code_r = rect(pub_r.pos.x - 46.0, y + 14.0, 38.0, 38.0);
        self.d.rounded(
            cx,
            code_r,
            19.0,
            if self.code_drawer_open {
                alpha(rgb(0x38, 0xBD, 0xF8), 0.30)
            } else {
                alpha(white, 0.12)
            },
        );
        self.d.label(cx, code_r, true, 12.0, alpha(white, 0.88), HAlign::Center, "</>");
        self.push_hit(code_r, HitAction::ToggleCodeDrawer);

        // Center waveform + status label
        let cx_mid = mic_r.pos.x + 56.0;
        let mid_w = (code_r.pos.x - cx_mid - 8.0).max(40.0);
        let level = match &snap {
            VoiceSnapshot::Recording { level, .. } => (*level).max(0.30),
            _ => 0.30 + (t * 2.2).sin().abs() * 0.25,
        };
        let weights = [0.35f32, 0.72, 1.0, 0.82, 0.50, 0.35];
        for (i, w_s) in weights.iter().enumerate() {
            let wobble = (t * 4.0 + (i as f32) * 1.1).sin() * 0.22 + 0.78;
            let bh = (5.0 + level * *w_s * wobble * 16.0).clamp(5.0, 20.0) as f64;
            let bx = cx_mid + (i as f64) * 8.0;
            if bx + 4.0 < cx_mid + mid_w {
                self.d.rounded(cx, rect(bx, y + 12.0 + (20.0 - bh) * 0.5, 4.0, bh), 2.0, rgb(0x38, 0xBD, 0xF8));
            }
        }
        let status_txt = if recording {
            "Listening\u{2026} tap Send".to_string()
        } else if transcribing {
            "Transcribing voice\u{2026}".to_string()
        } else if let Some(step) = agent_step {
            format!("AI: {step}")
        } else {
            let _ = project;
            "Tap & speak to refine\u{2026}".to_string()
        };
        self.d.label_elided(
            cx,
            rect(cx_mid, y + 36.0, mid_w, 20.0),
            false,
            12.0,
            alpha(white, 0.82),
            HAlign::Left,
            &status_txt,
        );
        if crate::system_chat::is_turn_active() {
            self.push_hit(rect(cx_mid, y + 8.0, mid_w, h - 16.0), HitAction::OpenAssistant);
        } else if !recording && !transcribing {
            self.push_hit(rect(cx_mid, y + 8.0, mid_w, h - 16.0), HitAction::RefineSpeak);
        } else if transcribing {
            self.push_hit(rect(cx_mid, y + 8.0, mid_w, h - 16.0), HitAction::RefineCancelVoice);
        }
    }

    // ------------------------------------------------------------------
    // Screen 4: Step 3 & 4 — Publishing & Live Share
    // ------------------------------------------------------------------
    fn draw_publishing_screen(
        &mut self,
        cx: &mut Cx2d,
        project: &StudioProject,
        x: f64,
        mut y: f64,
        w: f64,
        t: f32,
        _tok: &ShellTokens,
    ) -> f64 {
        let ink = rgb(0x0F, 0x17, 0x2A);
        let muted = rgb(0x64, 0x74, 0x8B);
        let white = rgb(0xFF, 0xFF, 0xFF);
        let border = rgb(0xE2, 0xE8, 0xF0);
        let blue = rgb(0x02, 0x84, 0xC7);

        let is_live = project.stage == ProjectStage::Live;

        // Top Bar
        if matches!(self.screen, Screen::Workspace { .. }) {
            let back_r = rect(x, y, 88.0, 34.0);
            self.d.label(cx, back_r, true, 15.0, blue, HAlign::Left, "\u{2039} Build");
            self.push_hit(back_r, HitAction::SetStage(ProjectStage::Develop));
        }
        self.d.label(
            cx,
            rect(x + 80.0, y, w - 160.0, 34.0),
            true,
            18.5,
            ink,
            HAlign::Center,
            if is_live { "App Live" } else { "Publish App" },
        );
        y += 42.0;

        y = self.draw_stepper(cx, x, y, w, if is_live { ProjectStage::Live } else { ProjectStage::Publish });

        // App Store Listing Preview Card
        let list_h = 186.0;
        let list_r = rect(x, y, w, list_h);
        self.draw_card_box(cx, list_r, 24.0, white, border, false);

        let icon_r = rect(x + 16.0, y + 16.0, 58.0, 58.0);
        self.draw_grad_pill(cx, icon_r, 16.0, rgb(0x38, 0xBD, 0xF8), rgb(0x81, 0x8C, 0xF8));
        self.draw_icon_glyph(
            cx,
            rect(icon_r.pos.x + 6.0, icon_r.pos.y + 6.0, 46.0, 46.0),
            project.icon.shader_id(),
            rgb(0xE0, 0xF2, 0xFE),
            rgb(0xC0, 0x84, 0xFC),
            t,
        );

        let lx = icon_r.pos.x + 70.0;
        let lw = (w - 102.0).max(100.0);
        self.d.label_elided(cx, rect(lx, y + 14.0, lw, 24.0), true, 18.0, ink, HAlign::Left, &project.title);
        self.d.label_elided(cx, rect(lx, y + 38.0, lw, 18.0), false, 12.5, muted, HAlign::Left, &project.subtitle);

        let ver_pill = rect(lx, y + 60.0, 58.0, 22.0);
        self.d.rounded(cx, ver_pill, 11.0, rgb(0xF1, 0xF5, 0xF9));
        let v_txt = format!("v{}", project.semver);
        self.d.label(cx, ver_pill, true, 11.0, rgb(0x33, 0x41, 0x55), HAlign::Center, &v_txt);

        let cat_pill = rect(ver_pill.pos.x + 64.0, y + 60.0, 78.0, 22.0);
        self.d.rounded(cx, cat_pill, 11.0, rgb(0xF1, 0xF5, 0xF9));
        self.d.label(cx, cat_pill, true, 11.0, rgb(0x33, 0x41, 0x55), HAlign::Center, &project.category);

        // 3 miniature preview screen thumbnails
        let thumb_gap = 10.0;
        let thumb_w = (w - 32.0 - thumb_gap * 2.0) / 3.0;
        let thumb_y = y + 96.0;
        let thumb_h = 74.0;
        let thumb_labels = match project.template_id.as_deref() {
            Some("wanderatlas") => ["Itinerary", "Packing", "Live FX"],
            Some("auraflow") | Some("hydrate_orb") => ["Water Orb", "4-7-8 Breath", "Rituals"],
            Some("skypulse") => ["Sky Hero", "Hourly", "Cities"],
            Some("parislumiere") => ["Districts", "Seine Walk", "Phrases"],
            Some("pulsewire") => ["Tech Wire", "Briefing", "Saved"],
            _ => ["Home Orb", "Quick Add", "Daily Log"],
        };
        for (i, lbl) in thumb_labels.iter().enumerate() {
            let tr = rect(x + 16.0 + (i as f64) * (thumb_w + thumb_gap), thumb_y, thumb_w, thumb_h);
            if i == 0 {
                self.aurora.color_a = rgb(0x0D, 0x14, 0x2E);
                self.aurora.color_b = rgb(0x28, 0x1B, 0x54);
                self.aurora.orb_a = rgb(0x38, 0xBD, 0xF8);
                self.aurora.orb_b = rgb(0xA8, 0x55, 0xF7);
                self.aurora.radius = 12.0;
                self.aurora.time = t;
                self.aurora.mode = 1.0;
                self.aurora.draw_abs(cx, tr);
                self.d.label(cx, rect(tr.pos.x, tr.pos.y + thumb_h - 22.0, thumb_w, 18.0), true, 10.0, white, HAlign::Center, lbl);
            } else {
                self.draw_card_box(cx, tr, 12.0, rgb(0xF8, 0xFA, 0xFC), border, false);
                self.draw_icon_glyph(
                    cx,
                    rect(tr.pos.x + (thumb_w - 30.0) * 0.5, tr.pos.y + 12.0, 30.0, 30.0),
                    if i == 1 { 2.0 } else { 3.0 },
                    rgb(0x38, 0xBD, 0xF8),
                    rgb(0x63, 0x66, 0xF1),
                    t,
                );
                self.d.label(cx, rect(tr.pos.x, tr.pos.y + thumb_h - 22.0, thumb_w, 18.0), true, 10.0, muted, HAlign::Center, lbl);
            }
        }
        y += list_h + 18.0;

        // READY FOR APP HUB — Real Deterministic Pre-Flight Checks (2x2 green badges)
        let report: PreflightReport = store::run_preflight(project);
        self.d.label(
            cx,
            rect(x, y, w, 18.0),
            true,
            12.0,
            muted,
            HAlign::Left,
            if report.all_passed { "READY FOR APP HUB" } else { "PRE-FLIGHT CHECKS" },
        );
        y += 24.0;

        let pf_h = 104.0;
        let pf_r = rect(x, y, w, pf_h);
        self.draw_card_box(cx, pf_r, 22.0, white, border, false);
        let cw = (w - 34.0) * 0.5;
        for (i, check) in report.checks.iter().take(4).enumerate() {
            let col = i % 2;
            let row = i / 2;
            let br = rect(x + 12.0 + (col as f64) * (cw + 10.0), y + 12.0 + (row as f64) * 44.0, cw, 34.0);
            let (bg, fg, mark) = if check.passed {
                (rgb(0xDC, 0xFC, 0xE7), rgb(0x15, 0x80, 0x3D), "\u{2713}")
            } else {
                (rgb(0xFE, 0xE2, 0xE2), rgb(0xB9, 0x1C, 0x1C), "!")
            };
            self.d.rounded(cx, br, 12.0, bg);
            let txt = format!("{} {mark}", check.label);
            self.d.label_elided(cx, rect(br.pos.x + 8.0, br.pos.y, br.size.x - 16.0, 34.0), true, 11.5, fg, HAlign::Center, &txt);
        }
        y += pf_h + 18.0;

        // SHARE & LAUNCH
        self.d.label(cx, rect(x, y, w, 18.0), true, 12.0, muted, HAlign::Left, "SHARE & LAUNCH");
        y += 24.0;

        // Primary Hero Action Card: Publish to App Hub
        let hub_h = 114.0;
        let hub_r = rect(x, y, w, hub_h);
        self.aurora.color_a = rgb(0x17, 0x15, 0x52);
        self.aurora.color_b = rgb(0x02, 0x84, 0xC7);
        self.aurora.orb_a = rgb(0x38, 0xBD, 0xF8);
        self.aurora.orb_b = rgb(0x81, 0x8C, 0xF8);
        self.aurora.radius = 24.0;
        self.aurora.time = t;
        self.aurora.mode = 3.0;
        self.aurora.draw_abs(cx, hub_r);

        self.draw_icon_glyph(
            cx,
            rect(x + 16.0, y + 20.0, 44.0, 44.0),
            7.0,
            white,
            rgb(0x67, 0xE8, 0xF9),
            t,
        );
        self.d.label(
            cx,
            rect(x + 70.0, y + 18.0, w - 86.0, 24.0),
            true,
            17.0,
            white,
            HAlign::Left,
            if project.published_to_hub {
                "Submitted to App Hub \u{2713}"
            } else {
                "Publish to App Hub"
            },
        );
        let sub_line = if project.published_to_hub {
            format!("Pre-check passed \u{00b7} SHA256 {}", &report.bundle_hash[..10])
        } else {
            "One-tap submit \u{00b7} Deterministic gate \u{00b7} Zero CLI".to_string()
        };
        self.d.label_elided(
            cx,
            rect(x + 70.0, y + 42.0, w - 86.0, 18.0),
            false,
            12.0,
            alpha(white, 0.84),
            HAlign::Left,
            &sub_line,
        );

        let cta_w = 122.0;
        let cta_r = rect(x + w - cta_w - 14.0, y + hub_h - 44.0, cta_w, 34.0);
        self.d.rounded(cx, cta_r, 17.0, white);
        self.d.label(
            cx,
            cta_r,
            true,
            13.0,
            rgb(0x1E, 0x3A, 0x8A),
            HAlign::Center,
            if project.published_to_hub { "Update Hub" } else { "Publish Now" },
        );
        self.push_hit(hub_r, HitAction::PublishToAppHub);
        y += hub_h + 12.0;

        // Two Secondary Cards side-by-side: Install to Home | Share QR Pack
        let sec_w = (w - 10.0) * 0.5;
        let sec_h = 74.0;

        let home_r = rect(x, y, sec_w, sec_h);
        self.draw_card_box(cx, home_r, 20.0, white, border, false);
        self.draw_card_box(cx, rect(x + 12.0, y + 17.0, 40.0, 40.0), 12.0, rgb(0xE0, 0xF2, 0xFE), alpha(blue, 0.2), false);
        self.draw_icon_glyph(cx, rect(x + 18.0, y + 23.0, 28.0, 28.0), 8.0, blue, blue, t);
        self.d.label_elided(cx, rect(x + 60.0, y + 18.0, sec_w - 68.0, 20.0), true, 13.5, ink, HAlign::Left, if project.installed { "Open on Home" } else { "Install to Home" });
        self.d.label_elided(cx, rect(x + 60.0, y + 40.0, sec_w - 68.0, 16.0), false, 11.0, muted, HAlign::Left, "Keep on my phone");
        self.push_hit(home_r, HitAction::InstallToHome);

        let qr_x = x + sec_w + 10.0;
        let qr_r = rect(qr_x, y, sec_w, sec_h);
        self.draw_card_box(cx, qr_r, 20.0, white, border, false);
        self.draw_card_box(cx, rect(qr_x + 12.0, y + 17.0, 40.0, 40.0), 12.0, rgb(0xED, 0xE9, 0xFE), alpha(rgb(0x6D, 0x28, 0xD9), 0.2), false);
        self.draw_icon_glyph(cx, rect(qr_x + 18.0, y + 23.0, 28.0, 28.0), 9.0, rgb(0x6D, 0x28, 0xD9), rgb(0x0E, 0xA5, 0xE9), t);
        self.d.label_elided(cx, rect(qr_x + 60.0, y + 18.0, sec_w - 68.0, 20.0), true, 13.5, ink, HAlign::Left, "Share QR Pack");
        self.d.label_elided(cx, rect(qr_x + 60.0, y + 40.0, sec_w - 68.0, 16.0), false, 11.0, muted, HAlign::Left, "Send to friends");
        self.push_hit(qr_r, HitAction::ShareQrPack);

        y + sec_h + 24.0
    }

    // ------------------------------------------------------------------
    // Floating Frosted-Glass Bottom Nav Pill (Create · My Work · Publish)
    // ------------------------------------------------------------------
    fn draw_bottom_nav(
        &mut self,
        cx: &mut Cx2d,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        active: BottomTab,
        t: f32,
    ) {
        let nav_w = w.min(350.0);
        let nx = x + (w - nav_w) * 0.5;
        let nr = rect(nx, y, nav_w, h);
        self.draw_card_box(
            cx,
            nr,
            29.0,
            alpha(rgb(0xFF, 0xFF, 0xFF), 0.96),
            rgb(0xDC, 0xE4, 0xF0),
            false,
        );

        let tabs = [
            (BottomTab::Create, "Create", 5.0f32),
            (BottomTab::MyWork, "My Work", 2.0f32),
            (BottomTab::Publish, "Publish", 7.0f32),
        ];
        let pad = 6.0;
        let tw = (nav_w - pad * 2.0) / 3.0;
        for (i, (tab, label, icon_kind)) in tabs.iter().enumerate() {
            let tr = rect(nx + pad + (i as f64) * tw, y + 6.0, tw, h - 12.0);
            let is_on = active == *tab;
            if is_on {
                self.d.rounded(cx, tr, 23.0, rgb(0xDB, 0xEA, 0xFE));
            }
            let fg = if is_on { rgb(0x03, 0x69, 0xA1) } else { rgb(0x64, 0x74, 0x8B) };
            self.draw_icon_glyph(
                cx,
                rect(tr.pos.x + 12.0, tr.pos.y + (tr.size.y - 18.0) * 0.5, 18.0, 18.0),
                *icon_kind,
                fg,
                rgb(0x0E, 0xA5, 0xE9),
                t,
            );
            self.d.label(
                cx,
                rect(tr.pos.x + 32.0, tr.pos.y, tr.size.x - 38.0, tr.size.y),
                is_on,
                13.0,
                fg,
                HAlign::Left,
                label,
            );
            self.push_hit(tr, HitAction::Tab(*tab));
        }
    }

    fn execute_action(&mut self, cx: &mut Cx, action: HitAction) {
        match action {
            HitAction::Tab(tab) => {
                self.editing_idea = false;
                cx.hide_text_ime();
                self.scroll_y = 0.0;
                self.projects = store::load_all_projects();
                self.screen = match tab {
                    BottomTab::Create => Screen::Home,
                    BottomTab::MyWork => Screen::MyWork,
                    BottomTab::Publish => Screen::PublishOverview,
                };
            }
            HitAction::FilterCategory(cat) => {
                self.category = cat;
            }
            HitAction::HeroSpeak => {
                self.idea_draft.clear();
                self.idea_style = StylePreset::LiquidOrb;
                if let Ok(proj) = store::create_from_idea("", StylePreset::LiquidOrb) {
                    let id = proj.id.clone();
                    self.projects.insert(0, proj);
                    self.screen = Screen::Workspace { project_id: id };
                    self.scroll_y = 0.0;
                }
                voice_input::start(cx, VoiceTarget::StudioIdea);
            }
            HitAction::HeroTypeIdea => {
                self.idea_draft.clear();
                self.idea_style = StylePreset::LiquidOrb;
                if let Ok(proj) = store::create_from_idea("", StylePreset::LiquidOrb) {
                    let id = proj.id.clone();
                    self.projects.insert(0, proj);
                    self.screen = Screen::Workspace { project_id: id };
                    self.scroll_y = 0.0;
                    self.editing_idea = false;
                }
            }
            HitAction::OpenTemplate(tpl_id) => {
                match store::create_from_template(tpl_id) {
                    Ok(proj) => {
                        let id = proj.id.clone();
                        let title = proj.title.clone();
                        self.projects.insert(0, proj);
                        self.screen = Screen::Workspace { project_id: id };
                        self.preview_step = 0;
                        self.scroll_y = 0.0;
                        self.show_toast(format!("Created {title} from template"), false);
                    }
                    Err(e) => self.show_toast(e, true),
                }
            }
            HitAction::OpenProject(id) => {
                if let Some(p) = self.projects.iter().find(|p| p.id == id).cloned() {
                    self.idea_draft = p.idea.clone();
                    self.idea_style = p.style;
                    self.preview_step = 0;
                    self.screen = Screen::Workspace { project_id: id };
                    self.scroll_y = 0.0;
                }
            }
            HitAction::LaunchInstalled(app_id) => {
                store::request_shell_action(ShellAction::LaunchApp(app_id));
            }
            HitAction::BackToHome => {
                self.editing_idea = false;
                cx.hide_text_ime();
                self.scroll_y = 0.0;
                self.projects = store::load_all_projects();
                self.screen = Screen::Home;
            }
            HitAction::SetStage(stage) => {
                self.editing_idea = false;
                cx.hide_text_ime();
                if let Some(p) = self.current_project_mut() {
                    p.stage = stage;
                    let _ = store::save_project(p);
                }
                self.scroll_y = 0.0;
            }
            HitAction::SelectStyle(style) => {
                self.idea_style = style;
                if let Some(p) = self.current_project_mut() {
                    p.style = style;
                    let _ = store::write_project_files(p);
                }
            }
            HitAction::FocusIdeaInput => {
                if self.idea_draft.is_empty() {
                    if let Some(p) = self.current_project() {
                        self.idea_draft = p.idea.clone();
                    }
                }
                self.editing_idea = true;
                cx.show_text_ime(self.area, dvec2(40.0, 200.0));
            }
            HitAction::FinishIdeaEdit => {
                self.editing_idea = false;
                cx.hide_text_ime();
                let draft = self.idea_draft.trim().to_string();
                if !draft.is_empty() {
                    if let Some(p) = self.current_project_mut() {
                        p.idea = draft;
                        let _ = store::write_project_files(p);
                    }
                }
            }
            HitAction::IdeaSpeak => {
                self.editing_idea = false;
                cx.hide_text_ime();
                voice_input::start(cx, VoiceTarget::StudioIdea);
            }
            HitAction::IdeaStopVoice => {
                voice_input::stop(cx, true);
            }
            HitAction::IdeaCancelVoice => {
                voice_input::cancel(cx);
            }
            HitAction::BuildFromIdea => {
                self.editing_idea = false;
                cx.hide_text_ime();
                let draft = self.idea_draft.trim().to_string();
                let style = self.idea_style;
                if let Some(p) = self.current_project_mut() {
                    if !draft.is_empty() {
                        p.idea = draft.clone();
                    }
                    p.style = style;
                    p.stage = ProjectStage::Develop;
                    let _ = store::write_project_files(p);
                    if crate::ai_host::can_transcribe() && !p.idea.is_empty() {
                        let prompt = format!(
                            "Build this OctoSense app: {} (style: {})",
                            p.idea,
                            p.style.title()
                        );
                        let _ = store::dispatch_ai_refinement(p, &prompt);
                    }
                }
                self.scroll_y = 0.0;
                self.show_toast("Building app with live GPU shader preview", false);
            }
            HitAction::RollbackVersion => {
                let res = self.current_project_mut().map(store::rollback_snapshot);
                if let Some(res) = res {
                    match res {
                        Ok(msg) => self.show_toast(msg, false),
                        Err(e) => self.show_toast(e, true),
                    }
                }
            }
            HitAction::TogglePreviewFocus => {
                self.preview_focus_orb = !self.preview_focus_orb;
            }
            HitAction::AddPreviewWater(delta) => {
                if delta >= 100 {
                    self.preview_ml = (self.preview_ml.saturating_add(delta)).min(9950);
                } else {
                    self.preview_step = self.preview_step.wrapping_add(delta);
                }
                self.preview_focus_orb = false;
            }
            HitAction::FullScreenPreview => {
                let res = self.current_project_mut().map(store::install_to_home);
                if let Some(res) = res {
                    match res {
                        Ok(app_id) => {
                            self.show_toast("Opening live app fullscreen\u{2026}", false);
                            store::request_shell_action(ShellAction::LaunchApp(app_id));
                        }
                        Err(e) => self.show_toast(e, true),
                    }
                }
            }
            HitAction::PolishChip(chip) => {
                let focus = if self.preview_focus_orb { "Hero Orb" } else { "Quick Actions" };
                let instruction = format!("Refine {focus}: make it {chip}");
                if let Some(p) = self.current_project_mut() {
                    match store::dispatch_ai_refinement(p, &instruction) {
                        Ok(()) => self.show_toast(format!("Refining: {chip}"), false),
                        Err(e) => self.show_toast(e, true),
                    }
                }
            }
            HitAction::RefineSpeak => {
                if let Some(p) = self.current_project() {
                    voice_input::start(
                        cx,
                        VoiceTarget::StudioProjectRefine {
                            project_id: p.id.clone(),
                            title: p.title.clone(),
                        },
                    );
                }
            }
            HitAction::RefineStopVoice => {
                voice_input::stop(cx, true);
            }
            HitAction::RefineCancelVoice => {
                voice_input::cancel(cx);
            }
            HitAction::ToggleCodeDrawer => {
                self.code_drawer_open = !self.code_drawer_open;
            }
            HitAction::OpenAssistant => {
                store::request_shell_action(ShellAction::OpenAssistant);
            }
            HitAction::InstallToHome => {
                let target_idx = match &self.screen {
                    Screen::Workspace { project_id } => {
                        self.projects.iter().position(|p| p.id == *project_id)
                    }
                    Screen::PublishOverview => (!self.projects.is_empty()).then_some(0),
                    _ => None,
                };
                if let Some(idx) = target_idx {
                    match store::install_to_home(&mut self.projects[idx]) {
                        Ok(app_id) => {
                            let name = self.projects[idx].title.clone();
                            self.show_toast(format!("{name} installed on Home \u{2713}"), false);
                            store::request_shell_action(ShellAction::LaunchApp(app_id));
                        }
                        Err(e) => self.show_toast(e, true),
                    }
                }
            }
            HitAction::ShareQrPack => {
                let target_idx = match &self.screen {
                    Screen::Workspace { project_id } => {
                        self.projects.iter().position(|p| p.id == *project_id)
                    }
                    Screen::PublishOverview => (!self.projects.is_empty()).then_some(0),
                    _ => None,
                };
                if let Some(idx) = target_idx {
                    match store::export_share_pack(&mut self.projects[idx]) {
                        Ok(path) => {
                            let name = path
                                .file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_default();
                            self.show_toast(format!("Share pack exported: {name}"), false);
                        }
                        Err(e) => self.show_toast(e, true),
                    }
                }
            }
            HitAction::PublishToAppHub => {
                let target_idx = match &self.screen {
                    Screen::Workspace { project_id } => {
                        self.projects.iter().position(|p| p.id == *project_id)
                    }
                    Screen::PublishOverview => (!self.projects.is_empty()).then_some(0),
                    _ => None,
                };
                if let Some(idx) = target_idx {
                    match store::prepare_apphub_submission(&mut self.projects[idx]) {
                        Ok(_) => {
                            let title = self.projects[idx].title.clone();
                            self.show_toast(
                                format!("{title} passed Pre-Flight & queued for App Hub \u{2713}"),
                                false,
                            );
                        }
                        Err(e) => self.show_toast(e, true),
                    }
                }
            }
            HitAction::DeleteProject(id) => {
                let _ = store::delete_project(&id);
                self.projects.retain(|p| p.id != id);
                self.show_toast("Project removed", false);
            }
            HitAction::DismissToast => {
                self.toast = None;
            }
        }
        cx.redraw_area(self.area);
    }

    fn hit_at(&self, pos: Vec2d) -> Option<HitAction> {
        // Reverse order so top-most controls (toast, buttons inside cards) win over card backgrounds.
        self.hits
            .iter()
            .rev()
            .find(|(r, _)| contains(*r, pos))
            .map(|(_, a)| a.clone())
    }
}

fn wrap_lines(text: &str, max_chars: usize, max_lines: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut cur = String::new();
    for ch in text.chars() {
        if ch == '\n' {
            lines.push(std::mem::take(&mut cur));
            if lines.len() >= max_lines {
                return lines;
            }
            continue;
        }
        cur.push(ch);
        if cur.chars().count() >= max_chars {
            if let Some(sp) = cur.rfind(' ') {
                if sp > max_chars / 2 {
                    let tail = cur[sp + 1..].to_string();
                    cur.truncate(sp);
                    lines.push(cur);
                    cur = tail;
                    if lines.len() >= max_lines {
                        return lines;
                    }
                    continue;
                }
            }
            lines.push(std::mem::take(&mut cur));
            if lines.len() >= max_lines {
                return lines;
            }
        }
    }
    if !cur.is_empty() && lines.len() < max_lines {
        lines.push(cur);
    }
    lines
}

impl Widget for StudioAppView {
    fn draw_walk(&mut self, cx: &mut Cx2d, _scope: &mut Scope, walk: Walk) -> DrawStep {
        self.ensure_init(cx.cx);
        cx.begin_turtle(walk, self.layout);
        let screen = cx.turtle().rect();
        self.d.begin_surface(cx);
        self.draw_all(cx, screen);
        self.d.end_surface(cx);
        cx.end_turtle_with_area(&mut self.area);
        DrawStep::done()
    }

    fn handle_event(&mut self, cx: &mut Cx, event: &Event, _scope: &mut Scope) {
        self.ensure_init(cx);

        // Consume any voice transcript delivered by `voice_input` for Studio.
        if let Some((target, text)) = voice_input::take_studio_transcript() {
            match target {
                VoiceTarget::StudioIdea => {
                    self.idea_draft = text.clone();
                    if let Some(p) = self.current_project_mut() {
                        p.idea = text.clone();
                        let _ = store::write_project_files(p);
                    }
                    self.show_toast(format!("Heard: \"{text}\""), false);
                    cx.redraw_area(self.area);
                }
                VoiceTarget::StudioProjectRefine { project_id, .. } => {
                    if let Some(p) = self.projects.iter_mut().find(|p| p.id == project_id) {
                        match store::dispatch_ai_refinement(p, &text) {
                            Ok(()) => self.show_toast(format!("Refining: \"{text}\""), false),
                            Err(e) => self.show_toast(e, true),
                        }
                    }
                    cx.redraw_area(self.area);
                }
                _ => {}
            }
        }

        match event {
            Event::Timer(te) if !self.anim_timer.is_empty() && self.anim_timer.is_timer(te).is_some() => {
                cx.redraw_area(self.area);
            }
            Event::TouchUpdate(tu) => {
                for t in &tu.touches {
                    match t.state {
                        TouchState::Start => {
                            if contains(self.viewport, t.abs) && self.touch_start.is_none() {
                                self.touch_start = Some((t.uid, t.abs, self.scroll_y, false));
                            }
                        }
                        TouchState::Move => {
                            if let Some((uid, start_pos, start_scroll, ref mut dragged)) =
                                self.touch_start
                            {
                                if uid == t.uid {
                                    let dy = start_pos.y - t.abs.y;
                                    if dy.abs() > 10.0 || (t.abs.x - start_pos.x).abs() > 10.0 {
                                        *dragged = true;
                                    }
                                    if *dragged {
                                        self.scroll_y =
                                            (start_scroll + dy).clamp(0.0, self.max_scroll);
                                        cx.redraw_area(self.area);
                                    }
                                }
                            }
                        }
                        TouchState::Stop => {
                            if let Some((uid, _start_pos, _start_scroll, dragged)) =
                                self.touch_start
                            {
                                if uid == t.uid {
                                    self.touch_start = None;
                                    if !dragged {
                                        if let Some(action) = self.hit_at(t.abs) {
                                            self.execute_action(cx, action);
                                        }
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            Event::MouseDown(e) => {
                if contains(self.viewport, e.abs) {
                    self.mouse_down = Some((e.abs, self.scroll_y, false));
                }
            }
            Event::MouseMove(e) => {
                if let Some((start_pos, start_scroll, ref mut dragged)) = self.mouse_down {
                    let dy = start_pos.y - e.abs.y;
                    if dy.abs() > 8.0 {
                        *dragged = true;
                    }
                    if *dragged {
                        self.scroll_y = (start_scroll + dy).clamp(0.0, self.max_scroll);
                        cx.redraw_area(self.area);
                    }
                }
            }
            Event::MouseUp(e) => {
                if let Some((_start, _scroll, dragged)) = self.mouse_down.take() {
                    if !dragged {
                        if let Some(action) = self.hit_at(e.abs) {
                            self.execute_action(cx, action);
                        }
                    }
                }
            }
            Event::Scroll(e) => {
                if contains(self.viewport, e.abs) {
                    self.scroll_y = (self.scroll_y - e.scroll.y).clamp(0.0, self.max_scroll);
                    cx.redraw_area(self.area);
                }
            }
            Event::TextInput(ti) if self.editing_idea => {
                if !ti.input.is_empty() {
                    self.idea_draft.push_str(&ti.input);
                    let draft = self.idea_draft.clone();
                    if let Some(p) = self.current_project_mut() {
                        p.idea = draft;
                    }
                    cx.redraw_area(self.area);
                }
            }
            Event::KeyDown(ke) if self.editing_idea => match ke.key_code {
                KeyCode::Backspace => {
                    self.idea_draft.pop();
                    let draft = self.idea_draft.clone();
                    if let Some(p) = self.current_project_mut() {
                        p.idea = draft;
                    }
                    cx.redraw_area(self.area);
                }
                KeyCode::ReturnKey => {
                    self.editing_idea = false;
                    cx.hide_text_ime();
                    let draft = self.idea_draft.clone();
                    if let Some(p) = self.current_project_mut() {
                        p.idea = draft;
                        let _ = store::write_project_files(p);
                    }
                    cx.redraw_area(self.area);
                }
                KeyCode::Escape => {
                    self.editing_idea = false;
                    cx.hide_text_ime();
                    cx.redraw_area(self.area);
                }
                _ => {}
            },
            _ => {}
        }
    }
}

#[derive(Script, ScriptHook)]
#[repr(C)]
pub struct DrawStudioAurora {
    #[deref]
    pub draw_super: DrawQuad,
    #[live]
    pub color_a: Vec4f,
    #[live]
    pub color_b: Vec4f,
    #[live]
    pub orb_a: Vec4f,
    #[live]
    pub orb_b: Vec4f,
    #[live(26.0)]
    pub radius: f32,
    #[live(0.0)]
    pub time: f32,
    #[live(0.0)]
    pub mode: f32,
}

#[derive(Script, ScriptHook)]
#[repr(C)]
pub struct DrawStudioCard {
    #[deref]
    pub draw_super: DrawQuad,
    #[live]
    pub color: Vec4f,
    #[live]
    pub border_color: Vec4f,
    #[live(1.0)]
    pub border_width: f32,
    #[live(20.0)]
    pub radius: f32,
    #[live(0.0)]
    pub selected: f32,
}

#[derive(Script, ScriptHook)]
#[repr(C)]
pub struct DrawStudioGradPill {
    #[deref]
    pub draw_super: DrawQuad,
    #[live]
    pub color_a: Vec4f,
    #[live]
    pub color_b: Vec4f,
    #[live(22.0)]
    pub radius: f32,
}

#[derive(Script, ScriptHook)]
#[repr(C)]
pub struct DrawStudioIcon {
    #[deref]
    pub draw_super: DrawQuad,
    #[live]
    pub color_a: Vec4f,
    #[live]
    pub color_b: Vec4f,
    #[live(0.0)]
    pub kind: f32,
    #[live(0.0)]
    pub time: f32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn studio_module_registers_and_creates_without_vm_errors() {
        let mut cx = Cx::new(Box::new(|_, _| {}));
        cx.with_vm(|vm| {
            vm.bx.captured_errors = Some(Vec::new());
            makepad_widgets::script_mod(vm);
            makepad_wm_theme::apply(vm);
            STUDIO_CREATOR_MODULE.register(vm);
            let value = script_eval!(vm, {
                use mod.widgets.*
                StudioAppView{}
            });
            let widget = WidgetRef::script_from_value(vm, value);
            let errors = vm.take_errors();
            assert!(errors.is_empty(), "StudioAppView VM errors: {errors:?}");
            assert!(
                widget.borrow::<StudioAppView>().is_some(),
                "StudioAppView widget must instantiate cleanly"
            );
        });
    }
}
