# OctoSense Home

English | [简体中文](README.zh-CN.md)

**New to the code?** Read the [desktop, Home, ROM and system-app walkthrough](../desktop/docs/code-walkthrough.md), then the [agent and Tokio walkthrough](../docs/architecture-walkthrough.md). The first follows launch, native hosting, script bundles, app data and Android platform boundaries.

> **Where this fits.** On a phone, OctoSense-hosted native modules and script apps run in the Home process (no desktop-style hosted process apps); ordinary Android apps still run in their own Android processes. The octos kernel is the APK's `liboctos.so` as a child process on Android, an in-process task on OpenHarmony, and absent on iOS. Apps still reach their agents only through the shell. Diagrams of the processes, an app agent's two lanes and a tool call with its approval: [How it fits together](../README.md#how-it-fits-together); the details: [docs/architecture.md](../docs/architecture.md) and [ADR 0004](../docs/adr/0004-native-apps-hosting-and-peers.md).

The OctoSense phone shell: a Makepad app that is the device's Home screen.
Home pages with live tiles and app pairs, a gesture layer, the shade
(notifications left, controls right), Recents, a live island for ongoing
activities, and hosted apps drawn in-process inside its tiles: App Hub and
the apps it runs, the system apps, Reference and Sheets, the Makepad apps
Calculator, Clock, Notes, Reminders and Weather (each with its own agent),
and the octos agent kernel as a service. (AppCard is not shipped for now; it links only with
`--features app-appcard`.)

Home is one of the three products in this repository (the
[root README](../README.md) has setup, the layout and CI). The ROM image that
preinstalls it with the privileged system side is [`rom/`](../rom/README.md).

## Relation to the desktop shell

Home was split from the desktop shell on 15 September 2026, at the tip of its
mobile shell chain, and the two copies lived in OctoSense-Desktop and
OctoSense-ROM (retired; merged into this repository), under `home/`, until both repositories merged into this one on
27 September 2026 ([ADR 0001](../docs/adr/0001-one-octosense-repository.md)).
Since then the shell exists once, in [`crates/shell`](../crates/shell)
(package `octosense-shell`), which both packages link; this package adds
the entry point (`src/main.rs`, an `App` that wraps the shell's) and the
built-in Settings app (`src/settings_*.rs`, `src/android_settings.rs`). The
phone build is the `mobile_only`
configuration: `build.rs` turns it on for Android, and `--features
mobile-only` turns it on elsewhere. `upstream/makepad.json` records which
window-manager files were imported from Makepad; `scripts/upstream.py`
compares and merges them ([docs/upstream.md](docs/upstream.md)).

## Build and run

Prepare the pinned sources once from the repository root
(`python3 tools/setup.py`, see the [root README](../README.md#set-up)), then
run cargo from this directory: `phone/.cargo/config.toml` selects the
phone's system apps.

**On a desktop**, the phone shell in a phone-sized window with App Hub, the
eight system apps and the built-in Settings (only macOS is built in CI):

```sh
cargo run --release -p octosense-home --features mobile-only
```

| Switch | Effect |
| --- | --- |
| `--features mobile-apps` | Also link the native modules Reference and Sheets; not AppCard |
| `--features app-appcard` | Also link the AppCard assistant, which is not shipped by default for now |
| `-- --module <id>` | Host a linked module in-process instead of as a child process |
| `-- --test-action <name>` | Fire a shell action at startup (see [Run on a desktop](#run-on-a-desktop)) |
| `MAKEPAD_WM_TEST_APP=<app>[:<count>]` | Launch an app (count times) once the shell is up |
| `MAKEPAD_APP_CONFIG='{"mail_demo":true}'` | Serve Mail from a demo mailbox (password `demo`) |
| `OCTOSENSE_HOME=<dir>` | Keep state somewhere other than `~/.octosense` |

**Android APK.** `rom/scripts/build-home.sh` (a wrapper for
`build-home.py`) builds the Home APK and its System Bridge APK, signs them
together, bundles the octos kernel as `liboctos.so`, and writes
`OctoSenseHome.apk`, `OctoSenseBridge.apk` and a `build.json` receipt. It never
installs or flashes. A standalone development pair, signed with Makepad's
development key, from the repository root:

```sh
cargo build --release --manifest-path .sources/makepad/tools/cargo_makepad/Cargo.toml
rom/scripts/build-home.sh --variant standalone --development \
  --sdk /path/to/makepad-android \
  --android-sdk /path/to/android-sdk \
  --gradle-home /path/to/gradle-8.11.1 \
  --java-home /path/to/full-jdk \
  --packager .sources/makepad/target/release/cargo-makepad
```

You need a `cargo-makepad` Android SDK/NDK directory (`cargo-makepad makepad
android --sdk-path=<dir> install-toolchain`), the Android SDK with platform 35
and build-tools 35.0.0, a full JDK 17+ and Gradle 8.11.1; the script installs
none of them. Add `--dry-run` to print the plan; for a release, replace
`--development` with `--sign-key` and `--sign-cert` pointing at the existing
signer, kept outside the checkout. Use the pinned packager, not upstream's: it
carries this app's Java activity ([docs/build-tool.md](docs/build-tool.md)).
Signing, receipts and the ROM variant: [rom/docs/home-build.md](../rom/docs/home-build.md).

**Developer options and a test package.** `--development` selects signing
only. Add `--dev-mode` to compile Settings' developer options; this preserves
`--release` optimization and does not turn developer mode on. Normal builds
omit the feature. The build receipt records `development`, `dev_mode` and
`home_package`; ROM staging refuses developer-enabled artifacts.

Home normally uses `dev.makepad.octosense`. To build a test Home beside the
installed app, add `--package-name dev.makepad.octosense.studio` to the
standalone command above. The default output becomes
`rom/out/home/standalone-dev-mode/dev.makepad.octosense.studio/` when both options
are used. Install only that test Home APK; the accompanying Bridge retains its
existing package ID and must not replace the device's Bridge. The separate
Home does not receive privileged ROM services without satisfying their existing
package/signature checks.

The new build-plan and receipt paths are unit tested and dry-run checked.
APK and device validation remain separate.

**Studio in release Home** lets you create an offline app from a template
and choose **Publish → Install to Home**. You can reopen it from **All Apps**
without enabling developer mode.

**Studio project previews** require a build with Studio AI tools and a configured
model. Use **Build This App** or **Refine with text** with Developer Mode off.
The build can check and interact with its own disposable preview. Choose **Apply**
to save it. **Install to Home** is a separate action.

**Standalone Studio agent tools** require a development build and a grant. [App Studio
milestone 1](../docs/adr/0006-app-studio-on-the-phone.md) gives the `studio.*`
tools to the system agent and to an app's own agent for that app alone.
On Android, build a developer Home as above, install its Home APK beside
the store Home with `adb install`, then turn
developer mode on in that build (Settings → About phone, tap Build number seven
times, open Developer options, type `turn on developer mode` and choose Turn
on). From then on everything happens on the phone. In the system agent's chat,
ask it to work on an app bundle in its workspace: with the studio tools it
generates a design image to build from (when an image provider is configured),
checks the bundle, opens a live preview, taps and types into it, reads the
screenshots and the widget tree, fixes the script, installs the app as a
launcher tile whose state survives a restart, and uninstalls it on request
([the walkthrough](../docs/architecture-walkthrough.md#follow-app-studio-from-the-agent-to-a-working-app) lists the tools). A computer is needed only to build
and install that developer Home and, if you want device evidence, to run the
two device harnesses in `tools/` (the studio device probe below and
`studio-flow-device-test.py`). A developer-mode Home APK published with a Home
release would remove the build step. It would still be a download and an
install, since the updater refuses test packages.

The [studio device probe](../tools/studio-device-probe.py) checks denial, light/dark PNG output and background cancellation in that separate package. It needs a `--dev-mode` APK built with `MAKEPAD_FORCE_DEBUGGABLE=1` so `run-as` can provision test fixtures. The probe restores developer settings and returns to Home; it neither installs APKs nor tests model image delivery. Resolve startup permission prompts before running the probe; rendering does not need location access, which can remain denied. Launch fixtures (the `studio-render:` and `studio-flow:` test actions) are accepted only from the package's private `files/studio-fixture/` folder, where the probe writes them. Device execution was verified on a stock Xiaomi in October 2026 ([evidence](../docs/studio/xiaomi-revalidation.md)).

The manifest's `dev.makepad.android.APPLICATION_EXTENSION` metadata keeps
the Java integration class fixed when the application ID changes. Rebuild the
pinned packager after preparing runtime patches: an older loader may ignore
this setting and silently omit Android Back handling and other platform
integration in a custom package. After installing a test build, open News or
Photos and verify that an edge Back swipe returns to OctoSense Home.

**Launch-time test hooks.** Any app on the phone can start Home with intent
extras, so a release Home ignores the `makepad.*` test and provisioning
extras: the `test_actions` and demo settings in `makepad.APP_CONFIG`,
AppCard's `makepad.PROVISION_CONFIG` and seeding hooks, and the kernel's
`makepad.OCTOS_PROXY`. Only a development build (a debug build, or
`--features dev-mode`) reads them ([`launch_input.rs`](../crates/shell/src/launch_input.rs)).
`--dev-mode` (above) builds one. Give it a test `--package-name` and install
only its Home APK (**unverified** on a device):

```sh
rom/scripts/build-home.sh --variant standalone --development --dev-mode \
  --package-name dev.makepad.octosense.devtest \
  --sdk /path/to/makepad-android \
  --android-sdk /path/to/android-sdk \
  --gradle-home /path/to/gradle-8.11.1 \
  --java-home /path/to/full-jdk \
  --packager .sources/makepad/target/release/cargo-makepad
adb install rom/out/home/standalone-dev-mode/dev.makepad.octosense.devtest/OctoSenseHome.apk
adb shell am start -n dev.makepad.octosense.devtest/.MakepadApp \
  --es makepad.APP_CONFIG '{"test_actions":["launch-mail"]}'
```

On OpenHarmony, `rom/scripts/build-home-ohos.py --dev-mode` does the same
with a separate `--bundle-id`; a release Home's entry ability passes no
launch parameters on. Desktop `--test-action` flags are command-line
arguments, which only the local user can pass, and work in every build.

**OpenHarmony:** `python3 rom/scripts/build-home-ohos.py --deveco-home ...
--packager ... --signing-config ...` builds a normal OpenHarmony app with an
existing DevEco signing profile. For an unsigned portable build with the
public OpenHarmony 7 SDK, use `--unsigned-sdk` and `--hvigor-modules` with
`--packager`. Home requests edge-to-edge layout before loading its first page
so the system can choose the right window frame at startup. The system status
bar and navigation indicator stay visible. See the [build and Studio device
checks](../rom/docs/home-build.md#openharmony-home).
**iOS simulator:** from `phone/`,
`../.sources/makepad/target/release/cargo-makepad makepad apple ios --org=dev.makepad --app=octosense run-sim -p octosense-home --features mobile-only`.
Neither is built in CI.

## Application icons

Home uses the same green eight-petal OctoSense mark as the desktop package:

| Platform | Packaged artwork |
| --- | --- |
| Android | Five legacy launcher densities, adaptive foreground/background layers, and Android 13 monochrome artwork for themed icons; the normal manifest names these resources |
| iOS/iPadOS | `packaging/ios/icons/Assets.xcassets`, with correctly sized iPhone, iPad and App Store PNGs; opaque squares let iOS apply the corner mask |
| OpenHarmony | `ohos/icons/`, copied by `rom/scripts/build-home-ohos.py` over the pinned template's application, layered launcher and launch-window icons |
| Desktop preview | `resources/icon_*.png`, `icon.ico` and `icon.icns`, plus the workspace's Cargo icon environment |

The Android foreground fits the platform's
[adaptive-icon safe area](https://developer.android.com/develop/ui/compose/system/icon_design_adaptive).
The iOS catalog supplies the
[Apple app-icon slots](https://developer.apple.com/library/archive/documentation/Xcode/Reference/xcode_ref-Asset_Catalog_Format/AppIconType.html)
directly, avoiding Makepad's fallback that reuses one image at every size.
Normal builds consume committed assets. Regeneration and checks are documented
in [Application icons](../desktop/README.md#application-icons).

Android resources and iOS catalogs compile with the local platform tools;
OpenHarmony template replacement has a packaging regression test. Home was
freshly installed as `OctoSense Icons` (`dev.makepad.octosense.icontest`) on a
Pixel 7 Pro running Android 17: App info displays the branded adaptive icon
and the Home screen renders after launch. The original installation and
default Pixel Launcher were preserved. Android themed-icon mode and installed
iOS/OpenHarmony appearance remain
**unverified**.

`OctoSense Icons` was a command-line label override for that separate test
installation. Normal Android/iOS/desktop builds remain named **OctoSense**;
OpenHarmony retains its existing **OctoSense Home** name.

## The Home role

The activity offers the `HOME` intent filter and is `singleInstance`. On a device you control:

```sh
adb shell cmd package set-home-activity dev.makepad.octosense/.MakepadApp
```

or pick OctoSense in Android's Home chooser. A Home press or gesture then reaches the running shell as `Event::HomeIntent` and shows the home page.

After installing or choosing Home, enter it through Android's Home button or
gesture before testing side swipes. Starting the activity explicitly with
`am start` can put even the selected launcher in a standard activity task.
Android then limits side-gesture exclusions to 200 dp, so only a short strip
near the bottom pages correctly. The actual Home task reserves both side edges
throughout the page body; apps, expanded cards, the keyboard and overlays
release them for Back. This was verified on OnePlus 6 / Android 15.

The system still owns its bottom gesture zone, Recents (swipe-up-and-hold)
and status-bar shade. Three-button navigation is an alternative for those
system gestures; it is not required for Home's side paging:

```sh
adb shell cmd overlay enable-exclusive --category com.android.internal.systemui.navbar.threebutton
```

(`…navbar.gestural` restores gestures.) The privileged route — owning the gesture zone and Recents — is sized in [docs/android/launcher-plan.md](docs/android/launcher-plan.md) and not started.

## One Glance feed for all apps

Swipe right from the first Home page to see the shared Glance feed. Mail,
Calendar, News and other apps with the Glance capability publish into the same
host store. A card keeps its publishing app, account and item identity; tapping
its summary opens that card's workspace. Card/Chat uses that app's agent, while
Mail's Email/Chat workspace uses its saved reply draft. Returning closes the
workspace back to the shared feed. Mail does not need a separate Glance app.

The feed scrolls all retained cards, ordered by priority and recency. Only
visible summaries are painted; off-screen cards do not run their generated UI.
There is no four-card publisher quota or six-card phone cutoff. Retained
payload budgets and expiry bound storage independently of the scroll viewport.
Under payload pressure, older cards can retire; saved Mail drafts remain in
the Mail service.

A bound Mail reply leaves Glance after its saved send receipt confirms SMTP
acceptance. Its draft and receipt remain stored; the current success view stays
open until Back. Opening, editing, cancelling or an uncertain/failed send does
not complete a card. Restart and notification restore cannot resurrect the
accepted reply. New incoming messages still pass through the importance filter
and can publish their own cards; conversation-wide card/chat merging is not
implemented. Other apps retain their existing completion rules. See
[completion validation](../docs/testing/mail-completion-2026-10-05.md).

Separate Android test packages are separate copies of the shell, each with
private accounts and cards. They do not contribute cards to the normal Home.
Launcher acceptance must start from Android's actual Home role, swipe into
Glance and open cards from multiple publishers; opening a test package directly
does not establish that integration.

## Gestures

Home paging carries finger velocity into its settling spring. Search and Glance lists progressively resist pulling beyond an edge and rebound after release. A cancelled Home search pull retracts; a committed pull finishes opening before the keyboard takes focus. Reduced motion skips decorative settling while keeping direct dragging and in-bounds inertia. The shared Rust motion model has been exercised on a OnePlus 6 in a separate `dev.makepad.octosense.fluidtest` build; this is gesture validation, not a claim of hitch-free presentation on every device. Navigation prepares the search editor, a bounded set of result glyphs and the first Glance summaries across quiet Home frames; touching the screen suspends preparation. Offscreen launcher cells are culled before their icons or labels are resolved, including the neighboring page briefly exposed by spring overshoot.

Search and Glance group non-overlapping drawing to reduce GPU submissions. Once a search sheet is still, Home can retain its image for the closing fade while Android hides the keyboard; typing, selection and scrolling remain live. Query, catalog, geometry, appearance and editing changes retire the old image. A fast dismissal without a current capture uses normal drawing.

| Where | Gesture | Does |
|---|---|---|
| Home page, middle | pull down | Search, with its input focused and keyboard ready |
| Home page, right quarter | pull down | the shade's Controls (Wi-Fi, brightness, …) |
| Home page, left quarter | pull down | the shade's Notifications |
| Top edge, left / right | pull down | Notifications / Controls (as well) |
| Home page, including both side edges on Android | swipe sideways | pages: Glance ⇠ apps ⇢ App Library |
| App Library | drag | scrolls the grid; past either end it stretches and springs back (Back or Home closes it) |
| App Library or Search | swipe right across the content | returns to the Home page you left and dismisses the keyboard |
| Bottom band (above the system's) | swipe up / hold / sideways | Home / Recents / quick switch |
| Side edges inside an app or opened card | swipe in | Back; on Android Home, the side edges belong to paging |
| App icon | long press | Add to / remove from Home, dock, App info, Uninstall |
| Home-page icon | long press, then drag | Reorder the page (drop between icons), dock it (drop on the dock), make a folder (drop on another icon) or add to one (drop on a folder tile) |
| App pair tile | long press | Change either app, or remove the pair |
| Folder tile | long press | Remove one app, or the folder |
| App tile | long press | Remove the tile (the home menu's "Show hidden tiles" brings them back) |
| Empty home | long press | Widgets, Light/Dark appearance, Grid: 4 or 5 columns, Pull-downs (launcher shade or system-wide panel), System setup, Show hidden tiles |

On OpenHarmony, dismissing the keyboard leaves the Studio idea editor open. Tap the idea field again to resume typing. The keyboard bridge forwards the text to the editor without writing it to the debug log.

Android hosted apps reserve a 48-point bottom row for Home and Recents, outside the app's drawing and input viewport. The row disappears while the keyboard is shown, returning that space to the editor; Android's system Back remains available. Home and OpenHarmony retain their existing floating controls. Startup and resume no longer request location permission for the legacy GPS cache: it updates only when permission was already granted. Maps requests location only after **Your location** is tapped. That action requires the app's location grant and opens Android's normal permission flow; cached GPS reads and startup never request it. Until a real fix arrives, Maps keeps the previous named origin and explains how to choose another. Retained theme changes also keep existing labels wrapped, including message bodies filled after the view opens; an app’s explicit single-line flow remains respected. These follow-up changes require renewed device acceptance.

On Android the top edge is the system's: it opens the system-wide OctoSense panel when that is on (the OctoSense ROM; Home's side pulls then open search), and Android's own panel otherwise. OpenHarmony has no shade.

A pull commits from 40 % of the way (≈135 px on a 1080-wide phone); navigation swipes need the full distance or a flick. While a pull is in flight the page dims and a search field rises from the bottom with the finger; a committed gesture gives a short haptic tick. Until each hidden gesture has been used once, the home page shows a one-line hint for it (`crates/shell/src/mobile_hints.rs`; Android remembers what was seen). A second Home press on a settled home page returns to the primary page.

Search opens only by pulling down on Home; the App Library has no search bar. As in iOS, the search field sits at the bottom above the keyboard, the list stays empty until you type, and every keystroke narrows it: an app matches when its name, or a word in it (a capital inside a word counts, so "tube" finds YouTube), starts with what you typed, ignoring case and accents. Names that start with it come first, and Return opens the best match. In the App Library, a letter column on the right jumps the grid, and with usage access a "Suggested" row of recently used apps sits on top. Icons carry a dot while their app has a notification in the shade. Recents lists the hosted apps as cards and, with usage access granted in Android's Settings (the card in Recents opens it), a row of the Android apps used lately. Every tappable region is an accessibility node with a spoken label, so TalkBack and UI automation can read and activate the shell (verified with TalkBack installed and with a UiAutomation probe: accessibility focus lands on a node and its click action opens the app, the shade or the drawer; note that `adb shell input` taps bypass TalkBack's touch exploration, so a real screen-reader touch cannot be scripted). Labels follow Android's text size setting. The shell follows Android's dark theme and draws under transparent system bars; the shade's Dark mode tile overrides the appearance until the system setting next changes. The bridge's failure reasons reach the person as plain sentences (`result_copy` in `crates/shell/src/android_integration.rs`), never as reason codes.

Glance keeps compact publication summaries. A tap promotes the selected card into a resident, full-screen workspace above the feed, using the summary only as the animation origin. Other cards are covered and cannot receive input; the feed never reserves a larger item. **Email / Chat** share one row. Email gives most of its space to the editable message. **Original**, **Details** and **Review** share one compact action row; Details expands recipient and subject editing, and Review opens the exact-message approval surface. The original message and its headers scroll together. Text selection uses a muted blue-gray highlight without darkening the editor. When a landscape keyboard leaves very little height, body editing temporarily hides the title, tabs and action row; dismissing the keyboard restores them. Chat has a virtualized transcript and a composer above the keyboard. A confirmed model edit offers **View updated email** and reads the same authoritative draft. Back first dismisses the keyboard, then review, then the workspace. Returning to Glance keeps draft, unsent chat, pane and widget scroll state in the same process. Three inactive clean workspaces are cached; unsent human input is excluded from clean-cache eviction. Account invalidation or publication withdrawal retires the corresponding workspace. Drafts remain durable; unsent chat input is not promised across process death. No activity, app, agent or model generation is launched by the presentation transition. See [the Mail workflow](../docs/mail-composable-cards.md) for device evidence and the withdrawn UX score.

All publishers use that same workspace, including Calendar, News, Photos, YouTube and prototype Finance cards. An app with a declared agent gets a native **Card / Chat** row even when its published L0 or Splash UI does not embed `sys.chat`. The host binds that fallback conversation to the publisher, account and card, and attaches the publication data plus current L0 state as bounded, untrusted context. An existing explicit conversation keeps its declared thread. Chat does not invent tools or authorize external actions; an app without an agent has no Chat tab. Calendar is included in Home's system-app catalog; Finance is not a shipping system app.

Local L0 changes and interacted Splash isolates are also protected from clean-cache eviction. A data-only L0 republish keeps local state; a changed layout is deferred when the workspace contains local changes or unfinished chat. The feed can show the newer summary while that resident workspace keeps its interaction snapshot. Withdrawal, expiry or account invalidation retires it. This is in-process retention, not a generic durable app-state service. Mail's saved draft, editing tools and physical send approval remain Mail-specific; an installed Gmail app gets its own through the `gmail` service ([OAuth guide](../crates/oauth-service/README.md)).

## Built-in Settings

Open **OctoSense Settings** in the app catalog for shared themes, supported
display and sound controls, and device information. Its Octoscript–Makepad UI
follows live theme and text-size changes while preserving the current page.
Navigation, search, drafts, reviews and application event handlers execute in
[Octoscript controllers](resources/settings/controller); native code retains
rendering, text input and typed Android bindings. See the
[port design and validation status](../docs/adr/home/0005-settings-octoscript-controller.md).
Complete system Settings replacement is in progress; some areas still open
Android Settings. See the [current controls and validation](docs/android/settings.md),
[feature parity checklist](docs/android/settings-parity.md), and
[architecture decision](../docs/adr/home/0006-builtin-settings.md).

## System apps

News, Photos, Maps, Camera, Mail, AI providers and YouTube are contained script apps
([ADR 0004](../docs/adr/home/0004-system-apps-are-contained-script-apps.md)). Their
bundles live in [`apps/`](../apps/README.md) (`apps/<name>/bundle/`);
this directory's `system-apps.json` names which this Home ships and
mounts the artwork Home owns (Photos' sample library,
`apps/photos/resources/photos`). App Hub's Card runner runs each in its own
isolate under its manifest's policy, in the standalone Home and in the ROM
alike. Each keeps its short launcher id (`news` for `os.news`), so icons,
tiles and the dock are unchanged.

On Android, an enabled Mail agent also uses quiet, network-constrained background jobs approximately every 15 minutes; Android may delay them. It can collect and assess mail without opening Home. Only a model-approved `notify: true` card posts a native notification, whose tap reopens the original account-bound card. The importance policy is provisioned by the system agent; ordinary mail is skipped. Force-stop pauses jobs until the app is opened again. See [Mail events](../docs/mail-agent-events.md) and [ADR 0008](../docs/adr/0008-quiet-android-mail-jobs.md).

Mail reads and sends through the `mail` host service
([`apps/mail/host-service`](../apps/mail/host-service)): the person signs in on the host's own sheet, the
password stays in the keychain or behind an Android Keystore key, and the app
never holds a socket or a password. For a demo mailbox (password `demo`):

```sh
# desktop, from phone/
MAKEPAD_APP_CONFIG='{"mail_demo":true}' cargo run --release -p octosense-home --features mobile-only
# phone: a development test package (see Launch-time test hooks)
adb shell am start -n <test package>/.MakepadApp --es makepad.APP_CONFIG '{"mail_demo":true}'
```

The desktop command reads `MAKEPAD_APP_CONFIG` as a local setting; a phone
release build ignores it, so the phone line needs a development test package
(**unverified** since that change).

The earlier native News, Photos and Maps modules are deleted (native-apps ADR 0004 §1, [#113](https://github.com/OctoSense-org/OctoSense/pull/113));
none of the system apps has a native module any more.

### The octos kernel

The octos agent kernel is a Home service, independent of any app:
`octosense-kernel` ([`crates/kernel`](../crates/kernel)), feature
`octos-core` (default, and always on in Android, iOS and OpenHarmony
builds). Home starts it at startup with its data dir through the shell's AI
services ([`crates/ai-host`](../crates/ai-host/README.md)); nothing runs until a consumer
connects. Then there is one kernel per process: `liboctos.so serve --stdio`
from the APK's native lib dir on Android (every APK `rom/scripts/build-home.sh`
builds carries it), the core in-process on OpenHarmony, the binary named by
`OCTOS_APP_CORE_BIN` on a desktop (none otherwise), none on iOS. Its core
dir is `<data dir>/octos-home/.octos` on a phone and `OCTOS_APP_CORE_DIR`,
else `~/octos-home/.octos`, on a desktop. The AI providers app configures it
(below); AppCard (opt-in) and, next, Rinx connect to it and share it; it
stops when the last one leaves and on Home's shutdown. To build without it
(desktop only): `--no-default-features` plus the features you want, e.g.
`--features app-hub`.

**Talk to Octos** (off by default): **AI providers → Talk to Octos** turns on a loopback server so a web client or a terminal UI can talk to this device's assistant. While it is on, the kernel runs as `octos serve --host-managed` instead of `--stdio` and native apps keep working over its WebSocket; external clients get a separate token that opens the UI Protocol socket and nothing else. A web client pairs with a one-time code or the QR of its link; a terminal client of this user reads the private connection file. The server stays up when native apps close, until it is turned off or the shell exits. See [ADR 0003](../docs/adr/0003-shared-octos-client-access.md) and the [kernel guide](../crates/kernel/README.md).

### Apps' WebAssembly functions

Home's default build runs the `wasm` host service on Android: apps' own
WebAssembly functions (ADR 0011, [WebAssembly in OctoSense](../docs/wasm.md)),
feature `wasm-functions`, compiled by Cranelift. iOS and OpenHarmony builds
leave the runtime out, so a call there answers
`no service answers "wasm" on this device`.

### AI providers

AI providers (`os.ai-providers`) edits the octos kernel's LLM providers
through the `llm` host service ([`apps/ai-providers/host-service`](../apps/ai-providers/host-service)), which Home
registers at startup through [`crates/ai-host`](../crates/ai-host/README.md):

- the profile it writes is the kernel's, `<core dir>/profiles/_main.json`
  (`<data dir>/octos-home/.octos` on a phone; `OCTOS_APP_CORE_DIR` overrides
  it); on Android the keys are in that app-private profile, since octos
  reads them there;
- on Android the import sheet can **scan** a provider QR with the camera
  (Makepad's `cx.show_qr_scanner()`, makepad#31, in the runtime since
  `d0a9def5`) or read one from a **chosen image**
  (`QrImagePickActivity`: the system picker, the bytes handed over in a
  private cache file on the `qr.image.result` packet); elsewhere it takes a
  pasted code;
- after any change the service restarts the kernel (if one runs): its
  consumers reconnect to a fresh kernel that reads the new profile (AppCard
  keeps its window and sessions; a request in flight fails with "the octos
  kernel restarted").

## App Hub

App Hub (`apphub`) browses the signed OctoSense catalog, searches, shows app
details, installs verified bundles and keeps an installed-app Library.
Installed apps open in contained Card instances (`card`) and appear
separately in the launcher and Recents. Both come from App Hub's shared shell
crate `octosense-app-hub-app` (OctoSense-App-Hub `crates/app-hub-app`), linked
by the default `app-hub` feature and on every mobile build. The **Preview
catalog** switch shows the built-in apps while the live catalog is empty.

See the crate's
[README](https://github.com/OctoSense-org/OctoSense-App-Hub/blob/main/crates/app-hub-app/README.md)
(read the revision selected by the root `Cargo.toml`) and the [native design evidence](docs/design/app-hub/README.md).
App authors start with
[OctoSense App Flow](https://github.com/OctoSense-org/OctoSense-App-Flow) (formerly Design Flow).

## Run on a desktop

The same shell in a phone-sized window, on Metal, DirectX or OpenGL:

```sh
cargo run --release -p octosense-home --features mobile-only
cargo run --release -p octosense-home --features mobile-only -- --test-action island:demo --test-action capture:/tmp/shell.png
```

`--test-action` pushes fixtures (`island:demo`, `island:expand`, `page:<n>`,
`ask-appcard:<text>`, `launch-<app id>`, `taps:<x>,<y>@<s>`), and
`capture:<path>` writes the presented frame every 5 s, so a scripted run can
be inspected without a screen. `MAKEPAD_APP_CONFIG='{"test_actions":[...]}'`
passes the same list where arguments cannot be given. Without `mobile-only`
this package starts the universal desktop shell; the desktop product is
[`desktop/`](../desktop/README.md). It starts in **OctoSense Light** with
its bundled wallpaper; Omarchy and the other styles remain in the style menu.

## Performance

Target on the OnePlus 6 (Android 15, Adreno 630, 60 Hz): **≥ 55 fps with p95 frame intervals ≤ 20 ms** on every shell transition, and an idle screen that presents about once a second. As of 16 September 2026 the shade (open/close), pages, Group open/close, Recents both ways (empty and populated) and AppCard opening pass warm and fresh-process blocks; native SystemUI still shows no early skipped refresh where a few of ours do. The measured reason for the remaining early skips is the GPU's DVFS floor (257 MHz for the first ~120 ms of a gesture), so the working rule is: a transition frame must cost ≤ ~4.5 ms of GPU at 710 MHz. The unchanged Vulkan backend is slower (it serialises CPU and GPU and the clock never ramps under it) and is not a route to the target.

Measure with the phone tools:

- `scripts/measure_android_frames.py` — SurfaceFlinger presentation timestamps for one injected gesture, joined to the shell's markers when the app is launched with `--es makepad.TRACE phone.frames` (`[phone.frames]`, `[phone.input]`, `[phone.scene]` in logcat).
- The bench's `target/perf-artifacts/` helpers (`run_cases.py` for the scenario blocks, `kgsl_gpu_timeline.py` / `kgsl_frames_summary.py` for Adreno GPU execution time and clock per frame from kgsl ftrace) — described in [docs/android/perf-gap-analysis.md](docs/android/perf-gap-analysis.md).
- Three quick taps on the status-bar battery icon toggle the on-device frame monitor; three quick taps on the clock push the island demo, on a bench run only.

Records: [docs/android/](docs/android/README.md) (gap analysis, plan, launcher plan, validation log, Vulkan probe) and the earlier [docs/perf-mobile-shell.md](docs/perf-mobile-shell.md).

## Layout

- `src/main.rs`: the entry point: this package's `App` wraps the shell's
  (`#[deref] shell`) and adds the Settings runtime.
- `src/settings_*.rs`, `src/android_settings.rs`, `resources/settings/`: the
  built-in Settings app and its Android channels.
- `../crates/shell/src/mobile*.rs`: the phone layer of the shell. State and navigation (`mobile.rs`), the
  gesture recognizer (`mobile_gestures.rs`), the surface that draws home,
  drawer, keyboard and overlays (`mobile_surface.rs`), pages, tiles, groups,
  the shade, the island, the thinking octopus, the perf monitor.
- `../crates/shell/src/apps.rs`: which modules this build links, the system apps and
  installed apps as launcher rows, and how each is hosted.
- `../crates/shell/src/desk/phone.rs`: the desk's phone composition: hosted-app captures, the
  kept home scene and its blur pyramid, the compositor path.
- `resources/android/AndroidManifest.xml.template`: the activity (Home role,
  share and deep-link intents).
- `../crates/shell/resources/icons/apps/<style>/`: the shell's own icons for
  News and OctosMap, one 64x64 SVG per framework style, written by
  `python3 tools/build_app_icons.py` (`--sheet <path>` also renders a review
  sheet with `rsvg-convert`; **unverified** since the move: the script still
  writes `phone/resources/icons/apps/`). The renderer has no clip paths, masks, filters
  or text, so the art stays inside its tile by construction; a test holds the
  files to that.
- `../apps/appcard/module`: hosts the AppCard assistant (`octos-app`, in
  `../apps/appcard/app/app`). Opt-in only, on every target:
  `--features app-appcard` (it implies `octos-core`; the assistant connects
  to Home's kernel). Default, `mobile-apps` and native mobile builds leave
  the AppCard UI out, not the kernel service.
- `../apps/reference`: the reference module.
- `android/`: the System Bridge, contracts, Quickstep and SystemUI projects
  ([android/README.md](android/README.md)).
- `docs/`: records and recipes; `docs/android/` the performance and launcher
  records. The Home decisions (ADRs 0001–0006) are in
  [`../docs/adr/home/`](../docs/adr/README.md).

## Dependencies

Every external dependency is pinned once, at the repository root
([root README](../README.md#what-it-depends-on)):

- Framework: the Octoscript-Makepad release selected by
  `native-runtime.lock.json`; its `runtime.json` pins Makepad and OctoScript,
  checked out in `.sources/` with the reviewed Settings patch
  (`runtime-patches.lock.json`, `tools/runtime-patches/`). Every Makepad crate
  resolves to `.sources/makepad`, so the graph has one widgets/platform/script.
  How the fork relates to upstream Makepad and how a pin moves:
  [docs/makepad-fork.md](docs/makepad-fork.md).
- App Hub: `octosense-app-hub-app` and its backend crates, one revision for
  Home and the Mail and `llm` host services.
- In this repository, by path: the system-app bundles and host services
  (`apps/`), the shell (`crates/shell`) and its AI services
  (`crates/ai-host`), the octos kernel service (`crates/kernel`), the app-agent broker
  (`crates/app-peers`) and `octos-app` (`apps/appcard`). octos itself comes
  from `octos-org/octos` at one revision: as a Cargo dependency only on
  OpenHarmony (the in-process core) and in `app-appcard` builds.
- The kernel binary is not a Cargo dependency on Android: `liboctos.so` is
  cross-built from that revision and bundled at APK build time with
  `MAKEPAD_ANDROID_EXTRA_LIBS` by `rom/scripts/build-home.sh` (`--octos-kernel`
  for a prebuilt one, `--no-octos-kernel` for none;
  [docs/android-appcard-build.md](docs/android-appcard-build.md)). Without
  it the phone runs no kernel; the providers are still saved, and AppCard
  (if linked) falls back to its WebSocket transport and login screen.

## Tests and state

`cargo test --locked --features mobile-apps -p octosense-shell -p
octosense-home` runs the shell's unit tests (gestures, pages, island, shade,
groups, tiles) and Settings'. The full CI set is
`.github/workflows/phone.yml` (compile Home and its bundled modules, the
shell graph guards in `tools/check-shell-graph.sh`, and the tests of the
shell, Home, the AI services, App Hub admission and runtime policy).
`scripts/smoke.py` launches a release build under `MAKEPAD_REMOTE` and drives
it over HTTP. [docs/validation.md](docs/validation.md) and
[docs/android/validation-record.md](docs/android/validation-record.md) hold
the device validation.

State lives under `~/.octosense` on desktop and in the app's data directory on
Android; `OCTOSENSE_HOME` relocates it.

On a OnePlus 8T, OnePlus 13, OnePlus 15, or CMF Phone 1 running OpenHarmony 7, the Home packager accepts `--portable-hap` for a smaller download and the system gallery save dialog. [OpenHarmony build instructions](../rom/docs/home-build.md#openharmony-home)
