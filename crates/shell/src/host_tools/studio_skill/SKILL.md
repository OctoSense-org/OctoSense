---
name: app-studio
description: App Studio: mockup, write, check, preview, test and install an offline Splash app (manifest.json + main.splash) on this device with studio tools. Read before writing any main.splash.
---

# App Studio

App Studio runs an offline Splash app on this device while developer mode is
on. A **bundle** is a workspace folder holding `manifest.json` and
`main.splash`.

`main.splash` is **Splash**, not Swift, SwiftUI, Kotlin, JS or Lua: no
`VStack`, `struct`, `state {}` or `.padding()`. Only what `reference.md` lists
exists; invent nothing. Read `reference.md` in parts (`read_file` with
`start_line`/`limit`, ~300 lines) and start from `template/main.splash` and
`template/manifest.json`.

## A bundle

- `manifest.json`: `schema` 1; `id` `dev.studio.<name>` (lowercase, digits,
  `.` `-` `_`, <= 100 chars; last segment must not match a native app:
  `dev.studio.tip-calculator`, not `dev.studio.calculator`); `name` <= 64
  chars; `version` `0.1.0`; `capabilities` `["storage"]` if saving files,
  else `[]`. Omit `integrity`.
- `main.splash`: non-empty, <= 64 KiB, offline (no `://`, `http_resource(` or
  `{{assets}}`). Limits: <= 128 files, 2 MiB total, 512 KiB per file.
- Pass the **folder** as `bundle_path`, never a file.

## The loop (Image-First UX -> Live Splash)

1. *(Optional, great for new screens)* Generate a portrait mockup via
   `studio.image` (`"size": "1024x1536"`, `"class": "fast"` or `"strong"`),
   poll `{job}` while `state: "running"`, then inspect it with `view_image`
   for palette, typography and card hierarchy.
2. Write `manifest.json` and `main.splash` with `write_file` (follow
   `reference.md` iOS tokens and `uniform(...)` shader rules).
3. `studio.bundle_check` on the folder until it returns `app_id`.
4. `studio.open` with `bundle_path` (disposable preview); keep `instance_id`.
5. `studio.inspect`: view `path` with `view_image` (compare against your
   mockup), fix layout findings, pass exact selectors to `studio.input`
   (follow `next_offset` with `offset`).
6. Exercise controls with `studio.input`, check light/dark appearance, then
   `studio.close` and `studio.install`. `studio.uninstall` removes an install
   (close it first).

## Tools

- `studio.bundle_check {bundle_path}`: stages, lints and admits a private copy; returns `app_id` or first error.
- `studio.open {bundle_path}` or `{app_id}`: opens a preview or persistent install; returns `instance_id`.
- `studio.inspect {instance_id, offset?}`: PNG `path`, selectors page, `next_offset`, `snapshot_path` (full JSON).
- `studio.input {instance_id, widget_id, action, text?, delta_y?}`: `tap`, `text` or `scroll` on a visible enabled widget.
- `studio.close {instance_id}`: closes your instance.
- `studio.install {bundle_path}`: installs under `dev.studio.*`.
- `studio.uninstall {app_id}`: removes your install and data.
- `studio.image {prompt, size?, seed?, class?}` or `{job}`: generates one mockup/art PNG, or polls `job`; spends image budget.
- `studio.render {source_path, data_path?, dark?}`: renders an L0 glance card to PNG (not for app bundles).

## Examples

1. Mockup, check, preview, test and install `my-notes` (use ids/selectors from replies):
   `studio.image {"prompt": "Minimalist iOS portrait UI mockup of a notes app, light grouped background, white rounded cards, blue Add pill button", "size": "1024x1536", "class": "fast"}`
   (if `{"job": "j-7f3a", "state": "running"}`, poll `studio.image {"job": "j-7f3a"}` until `done`),
   `studio.bundle_check {"bundle_path": "my-notes"}`,
   `studio.open {"bundle_path": "my-notes"}`,
   `studio.inspect {"instance_id": "inst-1"}`,
   `studio.input {"instance_id": "inst-1", "widget_id": "root.entry", "action": "text", "text": "Buy milk"}`,
   `studio.input {"instance_id": "inst-1", "widget_id": "root.add", "action": "tap"}`,
   `studio.close {"instance_id": "inst-1"}`,
   `studio.install {"bundle_path": "my-notes"}`.
2. `studio.uninstall {"app_id": "dev.studio.my-notes"}` removes an install.
