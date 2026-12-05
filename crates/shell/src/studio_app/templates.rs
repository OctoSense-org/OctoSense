//! Curated starter templates and visual style presets for OctoSense Studio.
//!
//! Each template produces a complete offline Splash bundle (`manifest.json`,
//! `main.splash`, and `listing.json`) that passes App Studio's sandbox
//! admission and renders with live Makepad GPU shader surfaces out of the box.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TemplateCategory {
    All,
    Travel,
    Wellness,
    Weather,
    News,
}

impl TemplateCategory {
    pub const FILTERS: &'static [TemplateCategory] = &[
        TemplateCategory::All,
        TemplateCategory::Travel,
        TemplateCategory::Wellness,
        TemplateCategory::Weather,
        TemplateCategory::News,
    ];

    pub fn label(self) -> &'static str {
        match self {
            TemplateCategory::All => "All",
            TemplateCategory::Travel => "Travel",
            TemplateCategory::Wellness => "Wellness",
            TemplateCategory::Weather => "Weather",
            TemplateCategory::News => "News",
        }
    }
}

/// Visual icon glyph rendered by `DrawStudioOrbIcon`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum IconKind {
    WaterOrb,
    ZenRings,
    HabitDots,
    LedgerBars,
    FocusRing,
    SparkNotes,
}

impl IconKind {
    pub fn shader_id(self) -> f32 {
        match self {
            IconKind::WaterOrb => 0.0,
            IconKind::ZenRings => 1.0,
            IconKind::HabitDots => 2.0,
            IconKind::LedgerBars => 3.0,
            IconKind::FocusRing => 4.0,
            IconKind::SparkNotes => 5.0,
        }
    }
}

/// Visual style direction offered in Step 1 (Ideaing) so creators pick a look
/// in one tap without prompt engineering.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StylePreset {
    LiquidOrb,
    SunsetTide,
    MinimalInk,
}

impl StylePreset {
    pub const ALL: &'static [StylePreset] = &[
        StylePreset::LiquidOrb,
        StylePreset::SunsetTide,
        StylePreset::MinimalInk,
    ];

    pub fn id(self) -> &'static str {
        match self {
            StylePreset::LiquidOrb => "liquid_orb",
            StylePreset::SunsetTide => "sunset_tide",
            StylePreset::MinimalInk => "minimal_ink",
        }
    }

    pub fn from_id(id: &str) -> Self {
        match id {
            "sunset_tide" => StylePreset::SunsetTide,
            "minimal_ink" => StylePreset::MinimalInk,
            _ => StylePreset::LiquidOrb,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            StylePreset::LiquidOrb => "Liquid Orb",
            StylePreset::SunsetTide => "Sunset Tide",
            StylePreset::MinimalInk => "Minimal Ink",
        }
    }

    pub fn prompt_hint(self) -> &'static str {
        match self {
            StylePreset::LiquidOrb => {
                "Deep midnight-indigo liquid glass hero card with a glowing 3D cyan-violet GPU shader orb and pastel-tinted interactive cards."
            }
            StylePreset::SunsetTide => {
                "Twilight purple-to-peach sunset gradient hero card with layered ocean wave shaders and soft frosted cards."
            }
            StylePreset::MinimalInk => {
                "Crisp alabaster editorial canvas with refined high-contrast typography, ultra-clean radial progress ring, and subtle hairline borders."
            }
        }
    }

    pub fn hero_colors(self) -> ([f32; 3], [f32; 3], [f32; 3]) {
        match self {
            StylePreset::LiquidOrb => (
                [0.06, 0.09, 0.21],
                [0.14, 0.14, 0.36],
                [0.22, 0.80, 0.96],
            ),
            StylePreset::SunsetTide => (
                [0.22, 0.13, 0.36],
                [0.82, 0.44, 0.54],
                [0.98, 0.82, 0.62],
            ),
            StylePreset::MinimalInk => (
                [0.95, 0.97, 0.99],
                [0.88, 0.92, 0.97],
                [0.08, 0.48, 0.96],
            ),
        }
    }
}

#[derive(Clone, Debug)]
pub struct StudioTemplate {
    pub id: &'static str,
    pub name: &'static str,
    pub subtitle: &'static str,
    pub tag: &'static str,
    pub category: TemplateCategory,
    pub store_category: &'static str,
    pub hub_app_id: Option<&'static str>,
    pub icon: IconKind,
    pub default_style: StylePreset,
    pub tint_rgb: (u8, u8, u8),
    pub accent_a: (u8, u8, u8),
    pub accent_b: (u8, u8, u8),
    pub starter_idea: &'static str,
}

pub const FLAGSHIP_WANDERATLAS_SPLASH: &str = include_str!("bundles/wanderatlas.splash");
pub const FLAGSHIP_AURAFLOW_SPLASH: &str = include_str!("bundles/auraflow.splash");
pub const FLAGSHIP_SKYPULSE_SPLASH: &str = include_str!("bundles/skypulse.splash");
pub const FLAGSHIP_PARISLUMIERE_SPLASH: &str = include_str!("bundles/parislumiere.splash");
pub const FLAGSHIP_PULSEWIRE_SPLASH: &str = include_str!("bundles/pulsewire.splash");

pub const TEMPLATES: &[StudioTemplate] = &[
    StudioTemplate {
        id: "wanderatlas",
        name: "WanderAtlas",
        subtitle: "Multi-day itineraries, packing ring & live FX",
        tag: "Travel",
        category: TemplateCategory::Travel,
        store_category: "travel",
        hub_app_id: Some("io.github.ymote.wanderatlas"),
        icon: IconKind::FocusRing,
        default_style: StylePreset::LiquidOrb,
        tint_rgb: (0xE0, 0xF2, 0xFE),
        accent_a: (0x0E, 0xA5, 0xE9),
        accent_b: (0x0D, 0x94, 0x88),
        starter_idea: "A calm multi-day travel planner with glowing horizon hero, checkable itinerary stops, packing progress ring, and live currency conversion.",
    },
    StudioTemplate {
        id: "auraflow",
        name: "AuraFlow",
        subtitle: "3D hydration orb, 4-7-8 breath & calm habits",
        tag: "Wellness",
        category: TemplateCategory::Wellness,
        store_category: "health",
        hub_app_id: Some("io.github.ymote.auraflow"),
        icon: IconKind::WaterOrb,
        default_style: StylePreset::LiquidOrb,
        tint_rgb: (0xED, 0xE9, 0xFE),
        accent_a: (0x38, 0xBD, 0xF8),
        accent_b: (0x81, 0x8C, 0xF8),
        starter_idea: "A serene offline wellness sanctuary with a 3D liquid glass hydration orb, guided 4-7-8 breathing pacer, daily rituals, and mood journal.",
    },
    StudioTemplate {
        id: "skypulse",
        name: "SkyPulse",
        subtitle: "Live Open-Meteo sky hero, hourly & 6-day forecast",
        tag: "Weather",
        category: TemplateCategory::Weather,
        store_category: "weather",
        hub_app_id: Some("io.github.ymote.skypulse"),
        icon: IconKind::ZenRings,
        default_style: StylePreset::SunsetTide,
        tint_rgb: (0xE0, 0xF2, 0xFE),
        accent_a: (0x02, 0x84, 0xC7),
        accent_b: (0xF5, 0x9E, 0x0B),
        starter_idea: "A live atmospheric weather studio powered by Open-Meteo with a dynamic sky sun shader, hourly curve, 6-day forecast, and city search.",
    },
    StudioTemplate {
        id: "parislumiere",
        name: "Paris Lumière",
        subtitle: "Curated Paris districts, Seine walks & phrases",
        tag: "Paris Guide",
        category: TemplateCategory::Travel,
        store_category: "travel",
        hub_app_id: Some("io.github.ymote.parislumiere"),
        icon: IconKind::SparkNotes,
        default_style: StylePreset::SunsetTide,
        tint_rgb: (0xFF, 0xED, 0xD5),
        accent_a: (0xD9, 0x77, 0x57),
        accent_b: (0x6D, 0x28, 0xD9),
        starter_idea: "An editorial Paris city guide with a golden-hour Eiffel dusk shader, curated arrondissements, checkable Seine walks, live Paris weather, and café phrases.",
    },
    StudioTemplate {
        id: "pulsewire",
        name: "PulseWire",
        subtitle: "Live HN & AI tech wire, briefings & bookmarks",
        tag: "Tech News",
        category: TemplateCategory::News,
        store_category: "news",
        hub_app_id: Some("io.github.ymote.pulsewire"),
        icon: IconKind::LedgerBars,
        default_style: StylePreset::MinimalInk,
        tint_rgb: (0xE0, 0xE7, 0xFF),
        accent_a: (0x4F, 0x46, 0xE5),
        accent_b: (0x0E, 0xA5, 0xE9),
        starter_idea: "A crisp editorial tech and AI news wire powered by Hacker News with live topic channels, instant search, story briefings, and local bookmarks.",
    },
    StudioTemplate {
        id: "habit_grid",
        name: "Habit Grid",
        subtitle: "Glowing daily streak matrix tracker",
        tag: "Wellness",
        category: TemplateCategory::Wellness,
        store_category: "productivity",
        hub_app_id: None,
        icon: IconKind::HabitDots,
        default_style: StylePreset::MinimalInk,
        tint_rgb: (0xDC, 0xFC, 0xE7),
        accent_a: (0x22, 0xC5, 0x5E),
        accent_b: (0x14, 0xB8, 0xA6),
        starter_idea: "A visual daily habit grid with glowing completion dots, one-tap check-ins, and streak highlights.",
    },
];

pub fn find_template(id: &str) -> Option<&'static StudioTemplate> {
    if id == "hydrate_orb" {
        return TEMPLATES.iter().find(|t| t.id == "auraflow");
    }
    TEMPLATES.iter().find(|t| t.id == id)
}

/// Sanitize an arbitrary title into a valid `dev.studio.<slug>` identifier.
pub fn slugify_app_id(title: &str) -> String {
    let mut slug = String::new();
    let mut prev_dash = false;
    for ch in title.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
    }
    let slug = slug.trim_matches('-');
    let base = if slug.is_empty() { "my-app" } else { slug };
    let reserved = [
        "news", "photos", "maps", "mail", "calendar", "camera", "notes", "reminders",
        "clock", "weather", "calculator", "sheets", "reference", "terminal", "browser",
        "files", "settings", "apphub", "studio", "updater", "rinx", "octoscode",
    ];
    let safe = if reserved.contains(&base) {
        format!("{base}-kit")
    } else {
        base.to_string()
    };
    let short: String = safe.chars().take(40).collect();
    format!("dev.studio.{short}")
}

/// Generate a valid ADR 0005 / Studio offline `manifest.json`.
pub fn generate_manifest(app_id: &str, title: &str, version: &str) -> Value {
    let clean_title: String = title.trim().chars().take(64).collect();
    let name = if clean_title.is_empty() {
        "My App".to_string()
    } else {
        clean_title
    };
    json!({
        "schema": 1,
        "id": app_id,
        "version": version,
        "name": name,
        "capabilities": ["storage"]
    })
}

/// Generate an App Hub compliant `listing.json` draft (Home ADR 0003 §8).
pub fn generate_listing(
    title: &str,
    subtitle: &str,
    description: &str,
    category: &str,
    version: &str,
) -> Value {
    json!({
        "schema": 1,
        "title": title,
        "subtitle": subtitle,
        "description": description,
        "category": category,
        "keywords": ["octosense", "studio", category],
        "platforms": ["openharmony", "android", "macos"],
        "age_rating": "4+",
        "license": "Apache-2.0",
        "version": version,
        "release_notes": "Created with OctoSense Studio.",
        "allow_remix": true
    })
}

/// Generate a complete, ready-to-run Makepad GPU-shader `main.splash` for a
/// starter template or custom idea + visual style preset.
pub fn generate_splash_source(
    title: &str,
    template_id: Option<&str>,
    style: StylePreset,
) -> String {
    match template_id {
        Some("wanderatlas") => return FLAGSHIP_WANDERATLAS_SPLASH.to_string(),
        Some("auraflow") | Some("hydrate_orb") => return FLAGSHIP_AURAFLOW_SPLASH.to_string(),
        Some("skypulse") => return FLAGSHIP_SKYPULSE_SPLASH.to_string(),
        Some("parislumiere") => return FLAGSHIP_PARISLUMIERE_SPLASH.to_string(),
        Some("pulsewire") => return FLAGSHIP_PULSEWIRE_SPLASH.to_string(),
        _ => {}
    }
    let safe_title = title.replace('"', "'");
    let (bg_hex, hero_a, hero_b, orb_a, orb_b, unit, goal, act1_n, act1_v, act2_n, act2_v, act3_n, act3_v) =
        match template_id {
            Some("zen_breath") => (
                "#xf4f3fb", "#x171438", "#x33246b", "#xa78bfa", "#x38bdf8",
                "min", 15, "Calm 4-7-8", 4, "Box Breath", 5, "Deep Reset", 8,
            ),
            Some("habit_grid") => (
                "#xf2fbf6", "#x0c2420", "#x15453c", "#x34d399", "#x38bdf8",
                "pts", 10, "Morning Run", 3, "Read 20m", 2, "Stretch", 2,
            ),
            Some("pocket_ledger") => (
                "#xfbf6f1", "#x261630", "#x5e2b4b", "#xfb923c", "#xf472b6",
                "usd", 120, "Coffee", 6, "Lunch", 18, "Transit", 5,
            ),
            Some("focus_pulse") => (
                "#xfbf4f4", "#x231530", "#x522142", "#xfb7185", "#xfbbf24",
                "min", 90, "Sprint", 15, "Deep Block", 25, "Flow", 45,
            ),
            Some("quick_notes") => (
                "#xf3f6fb", "#x111a36", "#x273569", "#x60a5fa", "#xc084fc",
                "notes", 10, "Idea", 1, "Task", 1, "Win", 1,
            ),
            _ => match style {
                StylePreset::SunsetTide => (
                    "#xf5f6fb", "#x2b1945", "#x9e4c6b", "#xfde68a", "#x38bdf8",
                    "ml", 2500, "Glass", 250, "Bottle", 500, "Tea", 150,
                ),
                StylePreset::MinimalInk => (
                    "#xf7f8fa", "#x141b2d", "#x273552", "#x38bdf8", "#x6366f1",
                    "ml", 2500, "Glass", 250, "Bottle", 500, "Tea", 150,
                ),
                StylePreset::LiquidOrb => (
                    "#xf3f6fb", "#x0d142c", "#x221b52", "#x38bdf8", "#xa855f7",
                    "ml", 2500, "Glass", 250, "Bottle", 500, "Tea", 150,
                ),
            },
        };

    format!(
        r#"let total = 0
let goal = {goal}
let entries = []

fn load() {{
    if fs.exists("state.json") {{
        let raw = fs.read("state.json").parse_json()
        if raw != nil {{
            if raw.total != nil {{ total = raw.total }}
            if raw.goal != nil {{ goal = raw.goal }}
            if raw.entries != nil {{ entries = raw.entries }}
        }}
    }}
    refresh()
}}

fn save() {{
    fs.write("state.json", ({{total: total, goal: goal, entries: entries}}).to_json())
}}

fn refresh() {{
    let pct = if goal > 0 {{ ((total * 100) / goal) }} else {{ 0 }}
    let rem = if total < goal {{ goal - total }} else {{ 0 }}
    ui.hero_total.set_text("" + total + " {unit}")
    ui.hero_pct.set_text("" + pct + "% of daily goal")
    ui.hero_rem.set_text(if rem == 0 {{ "Goal reached" }} else {{ "" + rem + " {unit} remaining" }})
    ui.live_badge.set_text("" + total + " {unit} live")
    ui.log_list.render()
}}

fn add_entry(label, amount) {{
    total = total + amount
    entries.push({{label: label, amount: amount}})
    save()
    refresh()
}}

fn undo_entry() {{
    if entries.len() == 0 {{ return }}
    let last = entries[entries.len() - 1]
    let kept = []
    for i in (entries.len() - 1) {{ kept.push(entries[i]) }}
    entries = kept
    total = total - last.amount
    if total < 0 {{ total = 0 }}
    save()
    refresh()
}}

fn reset_all() {{
    total = 0
    entries = []
    save()
    refresh()
}}

start_timeout(0.05, || load())

let ink = #x0f172a
let muted = #x64748b

SolidView{{width: Fill height: Fill flow: Down padding: 16 spacing: 14 draw_bg.color: {bg_hex}
    View{{width: Fill height: Fit flow: Right align: Align{{y: 0.5}}
        Label{{width: Fill text: "{safe_title}" draw_text.color: ink draw_text.text_style: theme.font_bold{{font_size: 26}}}}
        RoundedView{{width: Fit height: 32 padding: Inset{{left: 12 right: 12}} align: Align{{y: 0.5}} show_bg: true draw_bg +: {{color: #xdcfce7 border_radius: 16.0}}
            live_badge := Label{{text: "0 {unit} live" draw_text.color: #x15803d draw_text.text_style: theme.font_bold{{font_size: 13}}}}
        }}
    }}

    RoundedView{{width: Fill height: 210 padding: 20 flow: Right align: Align{{y: 0.5}} show_bg: true
        draw_bg +: {{
            color_a: {hero_a}
            color_b: {hero_b}
            orb_a: {orb_a}
            orb_b: {orb_b}
            pixel: fn() {{
                let sdf = Sdf2d.viewport(self.pos * self.rect_size)
                sdf.box(0.0, 0.0, self.rect_size.x, self.rect_size.y, 24.0)
                let bg = mix(self.color_a, self.color_b, self.pos.x * 0.7 + self.pos.y * 0.5)
                let uv = self.pos * self.rect_size
                let center = vec2(self.rect_size.x * 0.76, self.rect_size.y * 0.52)
                let r = min(self.rect_size.x, self.rect_size.y) * 0.34
                let d = length(uv - center)
                let glow = exp(-d / (r * 1.15)) * 0.45
                let col = bg + mix(self.orb_a, self.orb_b, self.pos.y) * glow
                if d < r {{
                    let n = (uv - center) / r
                    let rim = pow(clamp(d / r, 0.0, 1.0), 2.2)
                    let spec = exp(-length(n - vec2(-0.32, -0.36)) * 3.6) * 0.72
                    let sphere = mix(self.orb_a, self.orb_b, clamp(n.y * 0.55 + 0.5, 0.0, 1.0))
                    col = mix(sphere, vec4(1.0, 1.0, 1.0, 1.0), spec + rim * 0.25)
                }}
                let ring_p = uv - center
                let rx = ring_p.x * 0.92 + ring_p.y * 0.39
                let ry = (-ring_p.x * 0.39 + ring_p.y * 0.92) * 2.4
                let rd = abs(length(vec2(rx, ry)) - r * 1.28)
                let ring = exp(-rd * 0.45) * 0.55
                col = col + vec4(0.65, 0.94, 1.0, 1.0) * ring
                sdf.fill(col)
                return sdf.result
            }}
        }}
        View{{width: Fill height: Fill flow: Down spacing: 6 align: Align{{y: 0.5}}
            Label{{text: "DAILY LIVE PULSE" draw_text.color: #x94a3b8 draw_text.text_style: theme.font_bold{{font_size: 11}}}}
            hero_total := Label{{text: "0 {unit}" draw_text.color: #xffffff draw_text.text_style: theme.font_bold{{font_size: 36}}}}
            hero_pct := Label{{text: "0% of daily goal" draw_text.color: #xe2e8f0 draw_text.text_style: theme.font_bold{{font_size: 15}}}}
            hero_rem := Label{{text: "{goal} {unit} remaining" draw_text.color: #xcbd5e1 draw_text.text_style: theme.font_regular{{font_size: 13}}}}
        }}
    }}

    Label{{text: "QUICK ACTIONS" draw_text.color: muted draw_text.text_style: theme.font_bold{{font_size: 12}}}}
    View{{width: Fill height: Fit flow: Right spacing: 10
        GestureView{{width: Fill height: 92 on_tap: |x, y| add_entry("{act1_n}", {act1_v})
            RoundedView{{width: Fill height: Fill flow: Down align: Align{{x: 0.5 y: 0.5}} spacing: 4 show_bg: true draw_bg +: {{color: #xe0f2fe border_radius: 18.0 border_size: 1.0 border_color: #xbae6fd}}
                Label{{text: "+{act1_v} {unit}" draw_text.color: ink draw_text.text_style: theme.font_bold{{font_size: 15}}}}
                Label{{text: "{act1_n}" draw_text.color: muted draw_text.text_style: theme.font_regular{{font_size: 13}}}}
            }}
        }}
        GestureView{{width: Fill height: 92 on_tap: |x, y| add_entry("{act2_n}", {act2_v})
            RoundedView{{width: Fill height: Fill flow: Down align: Align{{x: 0.5 y: 0.5}} spacing: 4 show_bg: true draw_bg +: {{color: #xdcfce7 border_radius: 18.0 border_size: 1.0 border_color: #xbbf7d0}}
                Label{{text: "+{act2_v} {unit}" draw_text.color: ink draw_text.text_style: theme.font_bold{{font_size: 15}}}}
                Label{{text: "{act2_n}" draw_text.color: muted draw_text.text_style: theme.font_regular{{font_size: 13}}}}
            }}
        }}
        GestureView{{width: Fill height: 92 on_tap: |x, y| add_entry("{act3_n}", {act3_v})
            RoundedView{{width: Fill height: Fill flow: Down align: Align{{x: 0.5 y: 0.5}} spacing: 4 show_bg: true draw_bg +: {{color: #xffedd5 border_radius: 18.0 border_size: 1.0 border_color: #xfed7aa}}
                Label{{text: "+{act3_v} {unit}" draw_text.color: ink draw_text.text_style: theme.font_bold{{font_size: 15}}}}
                Label{{text: "{act3_n}" draw_text.color: muted draw_text.text_style: theme.font_regular{{font_size: 13}}}}
            }}
        }}
    }}

    View{{width: Fill height: Fit flow: Right align: Align{{y: 0.5}} spacing: 12
        Label{{width: Fill text: "TODAY'S LOG" draw_text.color: muted draw_text.text_style: theme.font_bold{{font_size: 12}}}}
        GestureView{{width: Fit height: 32 on_tap: |x, y| undo_entry()
            Label{{text: "Undo" draw_text.color: #x0284c7 draw_text.text_style: theme.font_bold{{font_size: 13}}}}
        }}
        GestureView{{width: Fit height: 32 on_tap: |x, y| reset_all()
            Label{{text: "Reset" draw_text.color: muted draw_text.text_style: theme.font_bold{{font_size: 13}}}}
        }}
    }}

    RoundedView{{width: Fill height: Fill padding: 14 flow: Down show_bg: true draw_bg +: {{color: #xffffff border_radius: 20.0 border_size: 1.0 border_color: #xe2e8f0}}
        log_list := ScrollYView{{width: Fill height: Fill flow: Down spacing: 10 on_render: || {{
            if entries.len() == 0 {{
                Label{{text: "Tap any quick action above to log your first entry." draw_text.color: muted draw_text.text_style: theme.font_regular{{font_size: 14}}}}
            }}
            for i in entries.len() {{
                let idx = entries.len() - 1 - i
                let item = entries[idx]
                View{{width: Fill height: Fit flow: Right align: Align{{y: 0.5}} padding: Inset{{top: 4 bottom: 4}}
                    Label{{width: Fill text: item.label draw_text.color: ink draw_text.text_style: theme.font_bold{{font_size: 15}}}}
                    Label{{text: "+" + item.amount + " {unit}" draw_text.color: #x0284c7 draw_text.text_style: theme.font_bold{{font_size: 14}}}}
                }}
                Hr{{}}
            }}
        }}}}
    }}
}}
"#
    )
}
