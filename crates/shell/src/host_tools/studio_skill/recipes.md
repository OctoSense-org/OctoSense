# Splash Visual Recipes, Palettes & Shader Hygiene

## Tested style palettes

Always paint root with `SolidView`. Each pairing here is >= 4.5:1: ink, muted, accent, success, danger and cyan on page/card; hero ink/muted on hero; accent ink on accent. Put `border_size`/`border_color` inside `draw_bg`.
- **Liquid Glass:** page `#x0b1024`, hero `#x161c3d`, card `#x1a2244`, border `#x2e3b6e`, ink `#xf8fafc`, muted `#x94a3b8`, accent `#x38bdf8` (ink `#x082f49`), success `#x34d399`, danger `#xfb7185`.
- **Warm Atelier:** page `#xfbf6ee`, hero `#x4d1f47`, card `#xfffffd`, border `#xe6d8c5`, ink `#x1f1916`, muted `#x6e5f55`, accent `#xb4533c` (ink `#xffffff`), hero ink `#xfff7ed`, hero muted `#xd9c2d3`, success `#x2f7d4e`, danger `#xc43c35`.
- **Swiss Press:** page `#xf4f5f7`, hero `#x0f172a`, card `#xffffff`, border `#xdbe2ea`, ink `#x0f172a`, muted `#x526071`, accent `#x2563eb` (ink `#xffffff`), hero ink `#xf8fafc`, hero muted `#x94a3b8`, success `#x15803d`, danger `#xb91c1c`.
- **Obsidian Pro:** page `#x0c1118`, hero `#x121d24`, card `#x151e28`, border `#x263545`, ink `#xf1f5f9`, muted `#x94a3b8`, accent `#x10b981` (ink `#x052e16`), cyan `#x22d3ee`, danger `#xf87171`.

## Mobile viewport rhythm (`~360–412pt` wide)

1. **Header (`Fit`, `Right`)**: 26–30pt title + muted subtitle left, compact pill right.
2. **Hero (`RoundedView`, `height: 160–220`)**: 40–52pt metric in hero ink + muted caption.
3. **Controls (`Fit`, `>= 44pt`)**: `GestureView` around `RoundedView` for rich cards; one `RoundedView` track (`padding: 4`) for segmented tabs.
4. **List (`Fill`)**: `ScrollYView{width: Fill height: Fill on_render: || { … }}`; render defaults on frame 1, then `start_timeout(0.05, || load())`.
5. **Multi-screen portrait phone apps (CRITICAL):**
   - **Never split list & detail side-by-side (`flow: Right`).** Keep tabs in `header := View{width: Fill height: Fit ... on_render: || { … }}` and ALL pages inside ONE `body := ScrollYView{width: Fill height: Fill flow: Down on_render: || { if tab == "detail" { … } elif tab == "add" { … } else { … } }}`. Call `ui.header.render()` + `ui.body.render()` on changes; never `ScrollYView{height: Fill}` inside `height: Fit`; seed default items in top-level `let` so frame 1 is populated.
   - **Never clip chips/stars:** put 4+ chips or 1–5 star buttons in `View{width: Fill height: Fit flow: Flow.Right{wrap: true} spacing: 8}` with `ButtonFlat{height: 44 margin: 0 ...}` (never fixed `height: 44` on the row).
   - **Reload after edits:** after editing `main.splash`, pass `studio.bundle_check` and call `studio.open` again before `studio.inspect`; call `view_image` on `path` when layout findings exist.

## `GestureView` + SDF card & `uniform(...)` shaders

Prefer `SolidView`/`RoundedView`. Inside `draw_bg +: { pixel: fn() { … } }`: zero args, no `let`/`theme.*`/`fs.*`/`ui.*` (bind `uniform(...)`, read `self.<name>`), branch-free SDF + `mix(a, b, clamp(t, 0.0, 1.0))`.

```splash
GestureView{width: Fill height: 96 on_tap: |x, y| add_entry(250)
    RoundedView{width: Fill height: Fill flow: Down align: Align{x: 0.5 y: 0.5} padding: 10 spacing: 6
        draw_bg +: {color: #xffffff border_radius: 16.0 border_size: 1.0 border_color: #xdbe2ea}
        View{width: 36 height: 36 show_bg: true draw_bg +: {
            tint: uniform(#xe0f2fe) fg: uniform(#x0284c7)
            pixel: fn() {
                let sdf = Sdf2d.viewport(self.pos * self.rect_size)
                sdf.box(0.0, 0.0, self.rect_size.x, self.rect_size.y, 10.0)
                sdf.fill(self.tint)
                sdf.circle(18.0, 18.0, 8.0)
                sdf.fill(self.fg)
                return sdf.result
            }
        }}
        Label{text: "+250 ml" draw_text +: {color: #x0f172a text_style: theme.font_bold{font_size: 15}}}
    }
}
```

## Visual rubric (`view_image` on `studio.inspect` `path`)

Zero `text_clipped`/`zero_size_widget`/`sibling_overlap`; `label_contrast` clean; cohesive palette; frame-1 populated, >=44pt targets, zero `runtime_errors`.
