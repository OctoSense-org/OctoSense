//! The system agent's skills (ADR 0013): one per craft engine linked into
//! this build, and App Studio's in a development build with the studio's
//! bundle tools (`host_tools::studio::skill`, ADR 0006), which the kernel
//! installs into its skills dir before every start
//! (`octosense_kernel::skills`).
//!
//! A skill teaches the system agent an engine on demand. octos lists each
//! skill's one-line description in the agent's system prompt; the agent
//! reads the skill's `SKILL.md` (what the engine can do, the tools it has
//! for it, the file rules, worked examples) when a request needs that
//! engine, and greps its generated references (`commands.md`,
//! `controls.md`, `functions.md`) instead of loading them. Only the summary
//! lines cost prompt space on every turn.
//!
//! Each engine service embeds its own skill (`apps/<family>/host-service/
//! skill/`, its `skill` module), so the set follows the build's features,
//! with the same gates that link the services (`apps::register_host_services`):
//! the sheet engine comes with `app-hub`, the photo engine and the ten
//! engines behind the system agent's engine tools with the desktop-only
//! `craft-engines` ([`engine_skills`]). An engine that is not linked has no
//! skill, and the kernel removes one an earlier build installed.

/// One linked engine's skill: its name and files.
pub type Skill = (&'static str, &'static [(&'static str, &'static str)]);

/// The skills of the engines linked into this build.
pub fn engine_skills() -> Vec<Skill> {
    #[allow(unused_mut)]
    let mut skills: Vec<Skill> = Vec::new();
    // The sheet engine: the native Sheets app's agent tools run on it
    // wherever App Hub is linked, Home included.
    #[cfg(feature = "app-hub")]
    skills.push((octosense_sheets_service::skill::NAME, octosense_sheets_service::skill::FILES));
    // The photo engine (Photos' `photos.info`) and the ten engines behind
    // the system agent's engine tools (`host_tools::engines::ENGINES`):
    // desktop only.
    #[cfg(feature = "craft-engines")]
    skills.extend([
        (octosense_photo_service::skill::NAME, octosense_photo_service::skill::FILES),
        (octosense_word_service::skill::NAME, octosense_word_service::skill::FILES),
        (octosense_deck_service::skill::NAME, octosense_deck_service::skill::FILES),
        (octosense_cad_service::skill::NAME, octosense_cad_service::skill::FILES),
        (octosense_light_service::skill::NAME, octosense_light_service::skill::FILES),
        (octosense_sound_service::skill::NAME, octosense_sound_service::skill::FILES),
        (octosense_design_service::skill::NAME, octosense_design_service::skill::FILES),
        (octosense_film_service::skill::NAME, octosense_film_service::skill::FILES),
        (octosense_effect_service::skill::NAME, octosense_effect_service::skill::FILES),
        (octosense_vector_service::skill::NAME, octosense_vector_service::skill::FILES),
        (octosense_pdf_service::skill::NAME, octosense_pdf_service::skill::FILES),
    ]);
    skills
}

/// This build's skills: the linked engines' and, where the studio's bundle
/// tools are (`host_tools::studio::skill::OFFERED`), App Studio's.
pub fn skills() -> Vec<Skill> {
    let mut skills = engine_skills();
    if crate::host_tools::studio::skill::OFFERED {
        skills.push((crate::host_tools::studio::skill::NAME, crate::host_tools::studio::skill::FILES));
    }
    skills
}

/// At startup (`system_chat::init`, before any kernel start): this build's
/// skills, for every kernel start from now on.
pub fn init() {
    #[cfg(kernel)]
    {
        use octosense_ai_host::kernel::skills::{set_managed, ManagedSkill};
        let managed = skills().into_iter().map(|(name, files)| ManagedSkill { name, files }).collect();
        for error in set_managed(managed) {
            makepad_widgets::log!("skills: not installed: {error}");
        }
    }
}

#[cfg(all(test, kernel))]
mod tests {
    use super::*;
    use octosense_ai_host::kernel::skills::{frontmatter, sync, validate, ManagedSkill, DESCRIPTION_BUDGET, MARKER};
    use std::collections::BTreeSet;

    fn managed() -> Vec<ManagedSkill> {
        skills().into_iter().map(|(name, files)| ManagedSkill { name, files }).collect()
    }

    /// The system agent's own tools for a skill's engine: its engine tools
    /// (`ENGINE_TOOLS`), the Sheets app's `agent.system_tools` for the sheet
    /// engine, none for the photo engine.
    #[cfg(feature = "app-hub")]
    fn granted(skill: &str) -> BTreeSet<String> {
        match skill {
            "sheet-engine" => crate::native_apps::APPS
                .iter()
                .find(|app| app.id == "sheets")
                .expect("the Sheets app")
                .system_tools
                .iter()
                .map(|t| t.to_string())
                .collect(),
            "photo-engine" => BTreeSet::new(),
            // App Studio: every studio tool the system agent is declared.
            crate::host_tools::studio::skill::NAME => crate::host_tools::studio::declarations(crate::host_tools::SYSTEM)
                .iter()
                .map(|tool| tool["name"].as_str().unwrap().to_owned())
                .collect(),
            #[cfg(feature = "craft-engines")]
            other => {
                let prefix = format!("{}.", other.strip_suffix("-engine").unwrap());
                crate::system_chat::grants::ENGINE_TOOLS.iter().filter(|t| t.starts_with(&prefix)).map(|t| t.to_string()).collect()
            }
            #[cfg(not(feature = "craft-engines"))]
            other => panic!("{other}: no such skill without craft-engines"),
        }
    }

    /// The tools a `SKILL.md`'s `## Tools` section lists: the backticked
    /// name that starts each bullet.
    #[cfg(feature = "app-hub")]
    fn listed_tools(body: &str) -> BTreeSet<String> {
        let mut in_tools = false;
        let mut tools = BTreeSet::new();
        for line in body.lines() {
            if let Some(heading) = line.strip_prefix("## ") {
                in_tools = heading.trim() == "Tools";
            } else if let Some(rest) = line.strip_prefix("- `").filter(|_| in_tools) {
                tools.insert(rest.split([' ', '`']).next().unwrap_or("").to_owned());
            }
        }
        tools
    }

    /// Each skill is one octos will list as written: a valid frontmatter,
    /// a one-line description within the budget, the name `<family>-engine`
    /// (App Studio's apart).
    #[test]
    fn every_linked_engine_skill_is_valid_and_within_its_budget() {
        let skills = managed();
        let names: BTreeSet<&str> = skills.iter().map(|s| s.name).collect();
        assert_eq!(names.len(), skills.len(), "one skill per engine");
        for skill in &skills {
            assert_eq!(validate(skill), Ok(()), "{}", skill.name);
            assert!(skill.name.ends_with("-engine") || skill.name == crate::host_tools::studio::skill::NAME, "{}", skill.name);
            let body = skill.files.iter().find(|(p, _)| *p == "SKILL.md").unwrap().1;
            let (_, description) = frontmatter(body).unwrap();
            assert!(description.len() <= DESCRIPTION_BUDGET, "{}: {} bytes", skill.name, description.len());
            assert!(!description.contains("placeholder"), "{}: write its description", skill.name);
        }
    }

    /// Exactly the linked engines have a skill: the sheet engine with App
    /// Hub, the photo engine and the ten with `craft-engines` (the
    /// desktop's default), none without either.
    #[test]
    fn only_linked_engines_have_skills() {
        let names: BTreeSet<&str> = engine_skills().iter().map(|(name, _)| *name).collect();
        let mut expected: BTreeSet<String> = BTreeSet::new();
        #[cfg(feature = "app-hub")]
        expected.insert("sheet-engine".to_owned());
        #[cfg(feature = "craft-engines")]
        expected.insert("photo-engine".to_owned());
        #[cfg(feature = "craft-engines")]
        expected.extend(crate::host_tools::engines::ENGINES.iter().map(|engine| format!("{}-engine", engine.family)));
        assert_eq!(names, expected.iter().map(String::as_str).collect::<BTreeSet<_>>());
        #[cfg(feature = "craft-engines")]
        assert_eq!(names.len(), 12);
    }

    /// App Studio's skill comes with the studio's bundle tools (a
    /// development build on unix with App Hub or on a native mobile target),
    /// and only then; its `SKILL.md` fits what the kernel shows the model of
    /// one `read_file` reply (4 KiB), so the agent reads it in one call.
    #[test]
    fn the_studio_skill_comes_with_the_studio() {
        use crate::host_tools::studio::skill::{FILES, NAME, OFFERED};
        let names: Vec<&str> = skills().iter().map(|(name, _)| *name).collect();
        assert_eq!(names.contains(&NAME), OFFERED);
        assert_eq!(names.len(), engine_skills().len() + usize::from(OFFERED));
        let body = FILES.iter().find(|(p, _)| *p == "SKILL.md").unwrap().1;
        assert!(body.len() <= 4096, "SKILL.md is {} bytes", body.len());
        for (path, text) in FILES {
            if path.ends_with(".md") {
                assert!(text.len() <= 4096, "{path} is {} bytes (a skill file keeps within 4 KiB)", text.len());
            }
        }
        assert!(body.contains("empty folder") && body.contains("write_file"));
        assert!(body.contains("saved copy"));
    }

    /// A topic file the agent is never told of is never read: each one is
    /// named in `SKILL.md`, in the index and in the description of the tool
    /// the agent calls first.
    #[test]
    fn every_studio_topic_file_is_named_where_the_agent_learns_of_it() {
        use crate::host_tools::studio::skill::{topics, FILES, OFFERED};
        let file = |name: &str| FILES.iter().find(|(path, _)| *path == name).unwrap().1;
        let topics: Vec<&str> = topics().collect();
        assert_eq!(topics, ["syntax.md", "widgets.md", "storage.md", "recipes.md", "debugging.md"]);
        for topic in &topics {
            let named = format!("`{topic}`");
            assert!(file("SKILL.md").contains(&named), "SKILL.md does not name {topic}");
            assert!(file("reference.md").contains(&named), "reference.md does not name {topic}");
        }
        if OFFERED {
            let tools = crate::host_tools::studio::declarations(crate::host_tools::SYSTEM);
            let check = tools.iter().find(|tool| tool["name"] == "studio.bundle_check").unwrap();
            let description = check["description"].as_str().unwrap();
            for topic in &topics {
                assert!(description.contains(topic), "studio.bundle_check does not name {topic}");
            }
        }
    }

    /// Rules an app's author cannot learn from an error on screen. The split
    /// into topic files left these out once.
    #[test]
    fn the_studio_skill_keeps_the_rules_that_fail_quietly() {
        use crate::host_tools::studio::skill::FILES;
        let all: String = FILES.iter().filter(|(path, _)| path.ends_with(".md")).map(|(_, text)| *text).collect();
        for rule in [
            "draws its widgets **once**, at build time",
            "**logged by the host**",
            "**stops its handler at that line**",
            "`first_low`",
            "`controls_unmeasured",
            "try { theme.ui_apple == true } catch { false }",
        ] {
            assert!(all.contains(rule), "no topic file says: {rule}");
        }
    }

    /// The colors of one palette under the roles its text gives them, as
    /// `recipes.md` and a style's prompt hint both write them: `page #x…`,
    /// `hero ink #x…`, and `accent #x… (ink #x…)` for a color's own ink.
    fn palette_roles(text: &str) -> std::collections::BTreeMap<String, String> {
        let mut roles = std::collections::BTreeMap::new();
        // The last role named outside a parenthesis, and the lowercase words
        // read since the last color.
        let (mut owner, mut words, mut inside) = (String::new(), Vec::new(), false);
        let text = text.replace('`', "");
        for raw in text.split_whitespace() {
            inside |= raw.starts_with('(');
            let token = raw.trim_matches(|c: char| "(),.;:".contains(c));
            if let Some(hex) = token.strip_prefix("#x") {
                let name = match words.join(" ").as_str() {
                    "cards" => "card".to_owned(),
                    "secondary" => "cyan".to_owned(),
                    other => other.to_owned(),
                };
                let role = if inside {
                    format!("{owner} {name}")
                } else {
                    owner = name.clone();
                    name
                };
                assert!(roles.insert(role.clone(), hex.to_owned()).is_none(), "{role} is given twice: {text}");
                words.clear();
            } else if !token.is_empty() && token.chars().all(|c| c.is_ascii_lowercase()) {
                words.push(token);
            }
            if raw.trim_end_matches([',', '.', ';']).ends_with(')') {
                inside = false;
            }
        }
        roles
    }

    /// WCAG contrast of two `rrggbb` colors.
    fn contrast(a: &str, b: &str) -> f64 {
        fn luminance(hex: &str) -> f64 {
            let channel = |at: usize| {
                let c = f64::from(u8::from_str_radix(&hex[at..at + 2], 16).unwrap()) / 255.0;
                if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * channel(0) + 0.7152 * channel(2) + 0.0722 * channel(4)
        }
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// `recipes.md` calls its palettes tested and puts a caption in the hero
    /// card. Every pairing it prescribes meets the contrast it claims, and
    /// the hint a build is given for a style carries the same colors, the
    /// hero's own included.
    #[test]
    fn every_pairing_a_studio_palette_prescribes_is_readable() {
        use crate::host_tools::studio::skill::FILES;
        use crate::studio_app::templates::StylePreset;
        let recipes = FILES.iter().find(|(path, _)| *path == "recipes.md").unwrap().1;
        assert!(recipes.contains("Each pairing here is >= 4.5:1"));
        for style in StylePreset::ALL {
            let title = style.title();
            let start = recipes.find(&format!("- **{title}:**")).unwrap_or_else(|| panic!("no palette for {title}"));
            // The bullet and the lines that continue it.
            let palette: Vec<&str> = recipes[start..]
                .lines()
                .enumerate()
                .take_while(|(n, line)| *n == 0 || line.starts_with("  "))
                .map(|(_, line)| line)
                .collect();
            let roles = palette_roles(&palette.join(" "));
            let color = |role: &str| roles.get(role).map(String::as_str).unwrap_or_else(|| panic!("{title} has no {role}"));
            let own_or = |own: &'static str, shared: &'static str| if roles.contains_key(own) { own } else { shared };
            let mut pairings = vec![
                (own_or("hero ink", "ink"), "hero"),
                (own_or("hero muted", "muted"), "hero"),
                ("accent ink", "accent"),
            ];
            for text in ["ink", "muted", "accent", "success", "danger", "cyan"] {
                if !roles.contains_key(text) && matches!(text, "success" | "danger" | "cyan") {
                    continue;
                }
                pairings.extend([(text, "page"), (text, "card")]);
            }
            // No palette role may collide with a reserved Splash keyword (e.g. `ok`).
            const RESERVED_SPLASH: &[&str] = &[
                "me", "scope", "self", "nil", "true", "false", "ok", "let", "var", "mut", "fn",
                "if", "elif", "else", "for", "in", "while", "loop", "match", "return", "break",
                "continue", "and", "or", "is", "do", "try", "use",
            ];
            for role in roles.keys() {
                assert!(
                    !RESERVED_SPLASH.contains(&role.as_str()),
                    "{title}: palette role '{role}' is a reserved Splash keyword"
                );
            }
            for (text, surface) in pairings {
                let ratio = contrast(color(text), color(surface));
                assert!(ratio >= 4.5, "{title}: {text} on {surface} is {ratio:.2}:1");
            }
            let hint = style.prompt_hint().split(';').next().unwrap();
            let hinted = palette_roles(hint);
            assert!(hinted.len() >= 8, "{title}: {hinted:?}");
            for (role, hex) in &hinted {
                assert_eq!(roles.get(role), Some(hex), "{title}: the hint's {role} is not the recipe's");
            }
            for role in roles.keys().filter(|role| role.starts_with("hero")) {
                assert!(hinted.contains_key(role), "{title}: the hint leaves out {role}");
            }
        }
    }

    /// A skill's `## Tools` are exactly the system agent's own tools for its
    /// engine: no tool it may not call, none it is granted left out. A grant
    /// change fails here until the skill says so too.
    #[cfg(feature = "app-hub")]
    #[test]
    fn each_skill_lists_exactly_the_tools_the_system_agent_has() {
        for skill in managed() {
            let body = skill.files.iter().find(|(p, _)| *p == "SKILL.md").unwrap().1;
            assert_eq!(listed_tools(body), granted(skill.name), "{}: its ## Tools against the grant", skill.name);
        }
    }

    /// The input schemas of the tools a skill's examples may call, by name:
    /// the Sheets app's for the sheet engine, an engine's own `tools.json`
    /// for the ten, none for the photo engine.
    #[cfg(feature = "app-hub")]
    fn schemas(skill: &str) -> std::collections::BTreeMap<String, serde_json::Value> {
        let from = |tools: &serde_json::Value| -> std::collections::BTreeMap<String, serde_json::Value> {
            tools
                .as_array()
                .unwrap()
                .iter()
                .map(|t| (t["name"].as_str().unwrap().to_owned(), t["input_schema"].clone()))
                .collect()
        };
        match skill {
            "sheet-engine" => {
                let manifest: serde_json::Value = serde_json::from_str(include_str!("../../../../native-apps.json")).unwrap();
                let sheets = manifest["apps"].as_array().unwrap().iter().find(|app| app["id"] == "sheets").expect("the Sheets app");
                from(&sheets["agent"]["tools"])
            }
            "photo-engine" => Default::default(),
            crate::host_tools::studio::skill::NAME => {
                from(&serde_json::Value::Array(crate::host_tools::studio::declarations(crate::host_tools::SYSTEM)))
            }
            #[cfg(feature = "craft-engines")]
            other => {
                let family = other.strip_suffix("-engine").unwrap();
                let engine = crate::host_tools::engines::ENGINES.iter().find(|e| e.family == family).expect("an engine");
                let manifest: serde_json::Value = serde_json::from_str(engine.tools_json).unwrap();
                from(&manifest["tools"])
            }
            #[cfg(not(feature = "craft-engines"))]
            other => panic!("{other}: no such skill without craft-engines"),
        }
    }

    /// `value` against the parts of a JSON Schema the tools use: types,
    /// enums, declared and required properties, items, and
    /// `additionalProperties` schemas.
    #[cfg(feature = "app-hub")]
    fn check_args(value: &serde_json::Value, schema: &serde_json::Value, at: &str) -> Result<(), String> {
        use serde_json::Value;
        let kind = |v: &Value| match v {
            Value::String(_) => "string",
            Value::Number(n) if n.is_i64() || n.is_u64() => "integer",
            Value::Number(_) => "number",
            Value::Bool(_) => "boolean",
            Value::Array(_) => "array",
            Value::Object(_) => "object",
            Value::Null => "null",
        };
        let types: Vec<&str> = match &schema["type"] {
            Value::String(t) => vec![t.as_str()],
            Value::Array(ts) => ts.iter().filter_map(Value::as_str).collect(),
            _ => vec![],
        };
        let k = kind(value);
        if !types.is_empty() && !types.contains(&k) && !(k == "integer" && types.contains(&"number")) {
            return Err(format!("{at}: a {k}, the schema takes {types:?}"));
        }
        if let Some(allowed) = schema["enum"].as_array() {
            if !allowed.contains(value) {
                return Err(format!("{at}: {value} is not one of {allowed:?}"));
            }
        }
        if let Some(obj) = value.as_object() {
            let props = schema["properties"].as_object();
            for (key, v) in obj {
                match (props.and_then(|p| p.get(key)), schema.get("additionalProperties")) {
                    (Some(s), _) => check_args(v, s, &format!("{at}.{key}"))?,
                    (None, Some(extra)) if extra.is_object() => check_args(v, extra, &format!("{at}.{key}"))?,
                    (None, _) if props.is_some() => return Err(format!("{at}: `{key}` is not a parameter")),
                    (None, _) => {}
                }
            }
            for required in schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str) {
                if !obj.contains_key(required) {
                    return Err(format!("{at}: `{required}` is required"));
                }
            }
        }
        if let (Some(items), Some(schema)) = (value.as_array(), schema.get("items")) {
            for (i, v) in items.iter().enumerate() {
                check_args(v, schema, &format!("{at}[{i}]"))?;
            }
        }
        Ok(())
    }

    /// Every call a skill's `## Examples` shows (`` `<tool> {json}` ``) names
    /// a tool of its engine, with arguments that tool's schema takes, so an
    /// example cannot teach a parameter that does not exist or leave out a
    /// required one.
    #[cfg(feature = "app-hub")]
    #[test]
    fn each_skill_example_calls_its_tools_as_their_schemas_say() {
        for skill in managed() {
            let body = skill.files.iter().find(|(p, _)| *p == "SKILL.md").unwrap().1;
            let schemas = schemas(skill.name);
            let examples = body.split("\n## Examples").nth(1).and_then(|rest| rest.split("\n## ").next()).unwrap_or("");
            let mut calls = 0;
            for span in examples.split('`').skip(1).step_by(2) {
                let Some((tool, args)) = span.split_once(' ').filter(|(_, args)| args.starts_with('{')) else { continue };
                let schema = schemas.get(tool).unwrap_or_else(|| panic!("{}: an example calls `{tool}`, not a tool of its engine", skill.name));
                let args: serde_json::Value =
                    serde_json::from_str(args).unwrap_or_else(|e| panic!("{}: `{span}` is not a JSON call: {e}", skill.name));
                if let Err(e) = check_args(&args, schema, tool) {
                    panic!("{}: `{span}`: {e}", skill.name);
                }
                calls += 1;
            }
            assert_eq!(calls == 0, schemas.is_empty(), "{}: {calls} example calls", skill.name);
        }
    }

    /// A skill's `SKILL.md` names its references by their file names, and
    /// every reference it ships is one it names.
    #[test]
    fn each_skill_points_at_the_references_it_ships() {
        for skill in managed() {
            let body = skill.files.iter().find(|(p, _)| *p == "SKILL.md").unwrap().1;
            for (path, _) in skill.files.iter().filter(|(p, _)| *p != "SKILL.md") {
                assert!(body.contains(&format!("`{path}`")), "{}: SKILL.md never mentions `{path}`", skill.name);
            }
        }
    }

    /// The kernel installs this build's skills into a core dir's skills dir,
    /// every file as embedded, and marks them as OctoSense's.
    #[test]
    fn the_kernel_installs_this_builds_skills() {
        let core = std::env::temp_dir().join(format!("octosense-skills-{}", uuid::Uuid::new_v4().simple()));
        let skills = managed();
        let synced = sync(&core, &skills).unwrap();
        assert_eq!(synced.dir, core.join("profiles/_main/data/skills"));
        assert_eq!(synced.current.len(), skills.len());
        assert!(synced.refused.is_empty(), "{:?}", synced.refused);
        for skill in &skills {
            let dir = synced.dir.join(skill.name);
            assert!(dir.join(MARKER).is_file(), "{}", skill.name);
            for (path, body) in skill.files {
                assert_eq!(std::fs::read_to_string(dir.join(path)).unwrap(), *body, "{}/{path}", skill.name);
            }
        }
        let again = sync(&core, &skills).unwrap();
        assert!(again.written.is_empty(), "nothing changed: {again:?}");
        let _ = std::fs::remove_dir_all(core);
    }
}
