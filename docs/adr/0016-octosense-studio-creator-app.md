# ADR 0016: OctoSense Studio as a first-class creator app and App Hub publishing workflow

- **Date:** 2026-12-04
- **Status:** Proposed; Phase 1 UI/UX mockups and app module implementation in progress.
- **Scope:** Elevating App Studio from a hidden developer-mode toolset inside Assistant to a first-class built-in creator app (`studio` / **OctoSense Studio**) with **Templates**, **My Work**, and a guided 4-stage pipeline (**Ideaing → Developing → Publishing → Live & Share**), enabling everyday users to turn spoken or typed ideas into native-feeling Makepad/Splash apps and publish them to **OctoSense App Hub**.
- **Relates to:** [ADR 0004](0004-native-apps-hosting-and-peers.md) (native apps, hosting and approvals); [ADR 0005](0005-app-contract.md) (app contract and bundles); [ADR 0006](0006-app-studio-on-the-phone.md) (App Studio on the phone); [ADR 0010](0010-shared-oauth-and-connected-apps.md) (shared GitHub OAuth); [ADR 0015](0015-macos-look-and-feel.md) (look and feel); [Home ADR 0002](home/0002-agentic-app-security-model.md) (contained app sandbox); [Home ADR 0003](home/0003-app-hub-and-store.md) (App Hub catalog, deterministic gate, agent scan, and `listing.json`); [Home ADR 0004](home/0004-system-apps-are-contained-script-apps.md) (trusted native tier vs contained script apps); App Hub [ADR 0002](https://github.com/OctoSense-org/OctoSense-App-Hub/blob/main/docs/adr/0002-github-attested-publisher-identity.md) (GitHub-attested publisher identity).

## Context

[ADR 0006](0006-app-studio-on-the-phone.md) proved that a phone can author, render, inspect, visually grade, and install a contained Splash app entirely on-device with no desktop compiler. Recent work added OpenAI Images 2.6 (`studio.image`), a 95/100 UX audit gate, native OpenHarmony microphone capture (`OH_AudioCapturer`), OpenAI `gpt-transcribe` bilingual speech-to-text, and a floating **Voice Refine** bar over live Studio apps.

Yet today a person who picks up an OctoSense phone still cannot discover or use Studio as a creative product:

1. **Studio is invisible.** There is no **Studio** app icon on Home. Building an app requires knowing to open **Assistant**, turning on **Developer mode** (7 taps on Build number), and asking for an app by chat.
2. **Developer mode is the wrong gate for everyday creators.** Developer mode overrides *every* approval across apps and enables destructive command execution (`dev.run`). Because of that high risk, developer mode expires after 8 hours or on restart — and every local `dev.studio.*` install vanishes with it (`studio_bundles.rs`). A creator building an offline habit tracker or shader visualizer should never need to disable OS security approvals just to keep their own app on their phone.
3. **All projects collide in one global chat thread.** Today every authored app shares the global system agent session (`_main:api:octosense#system`), causing context bloat (200+ messages), cross-project confusion, no visual project gallery, no version history or rollback, and no template library.
4. **No path from prototype to App Hub.** Publishing to **OctoSense App Hub** requires `listing.json`, validated icons and screenshots, deterministic gate checks, and a GitHub-attested release plus pull request. Normal users should never have to touch `git`, YAML workflows, or pull requests to publish an app they spoke into existence.

Just as video editors and photo apps turned every smartphone user into a media creator, **OctoSense Studio** must turn every OctoSense user into an app creator — with zero developer jargon and an unmistakable, fluent, dynamic interface that meets a **≥ 95/100 UX standard**.

## Decision

### 1. OctoSense Studio (`studio`) is a first-class trusted native module alongside App Hub

Like **App Hub** (`apphub`, Home ADR 0003 §7) and **Settings** (`settings`, Home ADR 0006), **OctoSense Studio** (`id: "studio"`, label `"Studio"`) ships as a linked native `AppModule` inside the shell (`crates/shell/src/studio_app/`), available on Home Page 1 across **OpenHarmony**, **Android**, and **macOS Desktop**.

Why trusted native module instead of a contained script app:
- Studio is App Hub's **creator counterpart**: it manages creator project directories, invokes `voice_input` (`gpt-transcribe`), runs `studio.image` (Images 2.6), launches live sandboxed preview isolates (`studio.open` / `studio.inspect`), manages persistent **Creator Sandbox** local installs, runs App Hub's deterministic pre-flight checker (`octosense-app-hub`), and invokes the host OAuth sheet (`crates/oauth-service`) for one-tap App Hub submission.
- Every *output* app built by Studio remains strictly contained under Home ADR 0002 (pure Splash/shader/asset bundle, manifest capability whitelist, 16 MiB heap cap, bounded storage jail, zero native code execution).

### 2. Creator Sandbox decouples safe app creation from high-risk Developer Mode

| Tier | Who enables it | Allowed app capabilities | Persistence | Approval model |
| --- | --- | --- | --- | --- |
| **Creator Sandbox** (Studio default) | Any user opening **Studio** (no Developer Mode required) | Offline Splash + GPU shaders + `storage` (≤ 1 MiB) + future explicit consented host APIs (`camera`, `audio`, `glance`) | **Persists across restarts** under `creator.local.*` (or migrated `dev.studio.*` personal installs) | Normal OS & App Hub sandbox containment; **never** grants `dev.run`, shell exec, or auto-approval of other apps |
| **Developer Mode** (ADR 0004 §13) | Explicit human 7-tap gesture in Settings | Full developer tooling (`dev.run`, cross-app overrides, raw test hooks) | Time-bounded (8 h on real profiles) | Unchanged |

Security invariant: **Creator Sandbox never widens the runtime sandbox of generated apps.** Even if an AI generates buggy or adversarial Splash code, the isolate enforces storage quota, offline/declared-host policy, heap cap, and zero secret-field input (Home ADR 0004).

### 3. Information Architecture & "Don't Make Me Think" UX Standard (≥ 95/100 Gate)

Studio itself is designed and verified using the **Image-First App Dev Flow** (high-res portrait UX mockups audited to **≥ 95/100** before and after implementation) against five weighted principles:

| Dimension | Weight | Standard |
| --- | --- | --- |
| **Clarity ("Don't Make Me Think")** | 30 | One obvious primary action per screen; plain human language (`Idea`, `Build`, `Publish`, `Live`) instead of jargon (`manifest`, `blake3`, `stdout`); zero dead-end screens |
| **Fluent & Modern Craft** | 25 | Apple HIG / liquid-glass elevation, crisp typographic hierarchy, balanced full-viewport density (zero empty dead lower half), WCAG AA+ contrast |
| **Dynamic & Living Feel** | 20 | Animated Makepad GPU shader surfaces (living aurora/glass creation orb, live voice waveform, pulsing step progress, animated build telemetry) — never a static webpage |
| **Touch Ergonomics & Flow** | 15 | ≥ 44 pt tap targets, bottom thumb-zone primary controls on mobile, instant back/stage switching without losing work |
| **Creator Completeness** | 10 | Seamless continuity across **Templates**, **My Work**, **Ideaing**, **Developing**, **Publishing**, and **Live & Share** |

#### Core Navigation & Screens

1. **Create / Home (Templates + My Work)**
   - **Dynamic Aurora Creation Hero**: One giant tap-to-speak or tap-to-type surface (`"What do you want to build?"`) backed by a real-time Makepad GPU shader orb that reacts to touch and voice amplitude.
   - **My Work Rail**: Horizontal cards of the user's projects showing app icon, stage pill (`Idea`, `Building`, `Ready`, `Published`), UX score badge (`96/100`), version (`v3`), and one-tap **Open** or **Continue**.
   - **Starter Templates**: Curated, ≥ 95/100 ready-to-remix templates (e.g., *Hydrate Orb*, *Focus Pulse*, *Pocket Ledger*, *Zen Breath*, *Habit Grid*, *Voice Notes*) with one-tap **Preview** and **Use Template**.
   - Floating bottom navigation pill: **Create** · **My Work** · **Publish**.

2. **Step 1 — Ideaing (Voice Brief + Visual Moodboard)**
   - Top 4-stage interactive Stepper: **`1 Idea`** → `2 Build` → `3 Publish` → `4 Live`.
   - Speak (`gpt-transcribe`) or type a rough idea; Studio turns it into a concise plain-language **App Blueprint** (`brief.json`: goal, key controls, capabilities in plain words like `Offline · Saves Locally · GPU Visuals`).
   - **Image-First Moodboard**: Calls `studio.image` (Images 2.6) to generate selectable visual style directions (e.g., *Liquid Glass Orb*, *Warm Editorial*, *Dark Neon Shader*) + app icon preview. User picks a visual direction with one tap — no prompt engineering required — then taps **`Build This App →`**.

3. **Step 2 — Developing (Live Preview + Voice Refine + Auto UX Gate)**
   - Live running interactive preview of the user's Splash app (or one-tap full-screen test with the floating **Voice Refine** bar).
   - **Voice Refine Bar**: Speak natural changes in any language (`"把这个球体做得更有流动感，配色更精致"`), or tap quick refinement chips (`More colorful`, `Add motion`, `Cleaner layout`, `Dark mode`).
   - **Live Telemetry & Safety Net**: Real-time step badge (`Inspecting…` → `Updating…` → `Checking…` → `UX 96/100 ✓`), automatic **UX Score Meter** (blocking publish if layout findings > 0 or score < 95/100), and **One-Tap Snapshot Rollback** (`v1 · v2 · v3 ↺`) before every AI edit.
   - Collapsible **Inspect Code** drawer for advanced creators who want to read or edit `main.splash` and `manifest.json` directly.

4. **Step 3 — Publishing (Auto Listing + Local Deterministic Pre-Flight Gate)**
   - **Auto-Filled Store Listing (`listing.json`)**: Studio captures multi-state screenshots from the running app, packs the app icon, and drafts title, subtitle, description, category, keywords, and release notes for one-tap review.
   - **Unforgeable Permissions Summary**: Derived deterministically from the resolved `manifest.json` policy (never editable as free text), matching App Hub's trust contract (Home ADR 0003 §8).
   - **On-Device Pre-Flight Gate**: Runs the exact `octosense-app-hub` deterministic checker locally before submission:
     - Valid reverse-DNS / creator app ID (non-reserved, non-conflicting)
     - Offline asset & bundle budget checks (≤ 2 MiB, zero unpermitted URLs, zero secret inputs)
     - Bundle integrity digest (`bundle_blake3`)
     - Headless layout & UX check (0 findings, ≥ 95/100)

5. **Step 4 — Live & Share (3-Tier Distribution)**
   - **Tier 1 — Install to My Home (Instant)**: Persistently installs the bundle onto the creator's own device Home screen under Creator Sandbox (`creator.local.<slug>`), surviving restarts.
   - **Tier 2 — Share Preview Pack (Friends / Testing)**: Exports a hash-verified `.octoapp` pack / shareable QR code so friends can preview or side-install inside the same contained sandbox, clearly labeled *"Creator Preview — Not Yet Reviewed by App Hub"*.
   - **Tier 3 — Publish to OctoSense App Hub (Public Store)**:
     - **Phase 2 (Zero-CLI GitHub Attested Pipeline — aligns with App Hub ADR 0002)**: User signs in once via OctoSense's existing GitHub OAuth host sheet ([ADR 0010](0010-shared-oauth-and-connected-apps.md), `crates/oauth-service`). Tapping **Publish to App Hub** automatically creates/updates the user's public repository (`<user>/octosense-app-<slug>`), pushes the verified bundle + release workflow, triggers a GitHub-attested release, opens the submission PR against `OctoSense-org/OctoSense-App-Hub`, and tracks review status (`Pre-check Passed` → `Automated Scan` → `Published`) right inside Step 4.
     - **Phase 3 (Creator Cloud for non-GitHub users)**: Optional OctoSense Creator publishing gateway that runs the identical deterministic + agent scan pipeline and signs admitted releases under the creator's OctoSense handle.
     - **Community Remix**: Published apps that opt into `allow_remix: true` show a **"Remix in Studio"** button in App Hub, cloning the verified source into a new Studio project with attribution.

### 4. Isolated Project Storage & Per-Project Agent Sessions

To eliminate context pollution and enable instant rollback, Studio stores each project in an isolated directory under the shell's app-data root (`<home>/studio/projects/<project_id>/`):

```text
studio/projects/<project_id>/
  project.json          # id, name, stage (idea|develop|publish|live), ux_score, version, template_id, app_id, publish_state
  brief.json            # structured goal, selected style, plain-language capability summary
  mockups/              # Images 2.6 concept PNGs + icon.png
  src/
    manifest.json       # ADR 0005 app manifest
    main.splash         # Splash source + Makepad GPU shaders
    listing.json        # App Hub store listing metadata (Step 3)
    assets/             # bounded offline artwork & screenshots
  snapshots/
    v1/ ... vN/         # immutable pre-edit snapshots for instant undo/compare
```

Each project binds to its own dedicated Octos conversation topic (`_main:api:octosense#studio:<project_id>`), scoped strictly to that project's `src/` folder and preloaded with the `app-studio` skill. In Phase 1 (before dedicated multi-topic routing lands in `system_chat`), Studio dispatches structured project-scoped refinement prompts through the existing `system_chat::send_with_note` bridge with explicit project path, brief, and target bundle metadata, while keeping project state and snapshots cleanly managed by `studio_app::store`.

## Consequences

### Positive
- Everyday users see a dedicated **Studio** app on Home and can go from voice idea → high-craft visual mockup → working interactive native-shader app → Home install → App Hub publish without touching a terminal or Developer Mode.
- Creator projects gain clean separation, template reuse, version rollback, and transparent pre-flight checks identical to App Hub's gate.
- Building Studio's own UI through the Image-First ≥ 95/100 UX flow guarantees a flagship, animated, native Makepad showcase on HarmonyOS/OpenHarmony, Android, and macOS.

### Trade-offs & Risks
- **Native module footprint:** Adding `studio_app` in `crates/shell` keeps binary overhead small (pure Makepad widgets + GLSL shaders reusing existing `voice_input`, `studio_bundles`, `studio_image`, and `octosense-app-hub` crates), with zero new external crate dependencies in Phase 1.
- **Creator local installs vs App Hub catalog trust:** Local `creator.local.*` installs must remain visually distinguishable from reviewed App Hub catalog apps (e.g., subtle creator badge in Studio/App Info) and must never claim `os.*` or catalog publisher namespaces.
- **GitHub OAuth write scopes:** Phase 2's zero-CLI GitHub publishing requires explicit user consent on the host OAuth sheet (`crates/oauth-service`) scoped only to creating/pushing the user's app repo and opening the App Hub PR; tokens never reach any script isolate.

## Phased Rollout Plan

1. **Phase 1 — Studio App MVP & ≥ 95/100 UX Foundation (this implementation)**
   - Draft ADR 0016 and produce high-resolution UX mockups audited to **≥ 95/100** across all 4 core views.
   - Implement `studio` linked `AppModule` (`crates/shell/src/studio_app/`) with Makepad GPU shaders (animated aurora hero orb, dynamic step pills, live voice waveform), custom launcher icon, and Home screen registration.
   - Implement **Templates** (6 starter blueprints including *Hydrate Orb*, *Focus Pulse*, *Zen Breath*, *Habit Grid*, *Pocket Ledger*, *Quick Notes*), **My Work** project store (`project.json` + snapshots + rollback), and full 4-stage interactive UI (**Ideaing → Developing → Publishing → Live & Share**).
   - Wire live voice input (`voice_input`), Images 2.6 concept generation (`studio.image`), real AI build & voice refinement (`system_chat`), live bundle check/preview/install (`studio_bundles`), and local pre-flight publishing checklist (`manifest.json` + `listing.json` generation & validation).
   - Verify live on physical **HUAWEI Mate 70 Air** (and **OnePlus 6T**) against the ≥ 95/100 UX gate.
2. **Phase 2 — Persistent Creator Sandbox & Zero-CLI App Hub Submission**
   - Decouple `creator.local.*` persistent installs from Developer Mode's 8-hour `DevTag` while retaining strict offline/storage Splash containment.
   - Add per-project isolated Octos session topics (`#studio:<project_id>`) and Tap-to-Refine widget overlay targeting.
   - Wire GitHub OAuth (`crates/oauth-service`) automated repo/release/attestation + `OctoSense-App-Hub` PR submission and live review status polling.
3. **Phase 3 — Remix Ecosystem & Agentic Apps**
   - Add **"Remix in Studio"** entry point inside App Hub product pages.
   - Add Glance card + `tools.json` Agentic App creator templates and optional Creator Cloud publishing for users without GitHub accounts.
