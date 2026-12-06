//! `shell/Ui/*.qml` — the widget kit every omarchy surface is built from,
//! ported to splash.
//!
//! The QML kit is a set of `BorderSurface`-based controls that all paint
//! themselves out of the same four state tokens (normal / hover-cursor /
//! selected / focus) at the alphas in `Commons/Style.qml`. Here that kit is
//! `ShellDraw`: one registered splash component carrying the shaders, the
//! two type faces and the icon sheet, with one method per QML component
//! (`button`, `toggle_switch`, `panel_slider`, `text_field`, `popup_card`,
//! `panel_section_header`, `panel_separator`, `panel_hero`,
//! `panel_action_button`, `cursor_surface`, `bar_widget`…). Every surface in
//! `shell/` draws through it, so they share one look exactly like the
//! original shares `Ui/`.
//!
//! Two things the FLAT material keeps from the source:
//!  * hard square corners (`Style.cornerRadius` is 0), and
//!  * flat fills plus a 1px border — no bevels, no glows, no gradients
//!    except the hyprland border gradient a theme may name.
//!
//! A desktop style's material (`MaterialTokens`, handed to the kit by
//! `set_material`) may replace a card with Liquid Glass at the material's
//! own corner radius; see `begin_surface`.

use makepad_widgets::gauss_view::{request_window_gauss, GaussBlurSnapshot, GAUSS_VIEW_LEVELS};
use makepad_widgets::*;

use super::{
    alpha, fade, BarTokens, ControlTokens, CtrlState, FontTokens, MaterialTokens, MenuTokens,
    NotificationTokens, ShellTokens, SpacingTokens, SurfaceTokens,
};

/// How [`ShellDraw::mac_panel_lights`] draws a panel's lights.
#[derive(Clone, Copy, Default)]
pub struct PanelLights {
    pub dark: bool,
    /// The panel is the one in front.
    pub front: bool,
    /// The pointer is on close.
    pub over: bool,
    /// Close is held down.
    pub down: bool,
}

script_mod! {
    use mod.prelude.widgets_internal.*
    use mod.widgets.*

    // A flat fill. Premultiplied so a translucent card composites over the
    // wallpaper the way the QML `Rectangle{color: Util.alpha(...)}` does.
    set_type_default() do #(DrawShellFill::script_shader(vm)) {
        ..mod.draw.DrawQuad
        color: #ffffff
        pixel: fn() {
            return vec4(self.color.rgb * self.color.w, self.color.w)
        }
    }

    // `BorderSurface`: a fill plus a hard square ring measured straight off
    // the quad edges. The ring takes two stops and an angle so a theme's
    // hyprland `active-border` gradient (what `[popups] border` resolves to)
    // draws as a gradient, exactly like `BorderOverlay`'s shape path.
    set_type_default() do #(DrawShellChrome::script_shader(vm)) {
        ..mod.draw.DrawQuad
        color: #00000000
        border_color: #ffffff
        border_color_end: #ffffff
        border_angle: 0.0
        border_width: 1.0
        pixel: fn() {
            let p = self.pos * self.rect_size
            let d = min(min(p.x, p.y), min(self.rect_size.x - p.x, self.rect_size.y - p.y))
            let cov = clamp((self.border_width - d) * 3.0 + 0.5, 0.0, 1.0)
            let rad = self.border_angle * 0.017453292
            let dir = vec2(cos(rad), sin(rad))
            let half = self.rect_size * 0.5
            let extent = max(abs(dir.x) * half.x + abs(dir.y) * half.y, 0.001)
            let t = clamp(0.5 + dot(p - half, dir) / (2.0 * extent), 0.0, 1.0)
            let bc = mix(self.border_color, self.border_color_end, t)
            let c = mix(self.color, bc, cov * self.border_color.w)
            return vec4(c.rgb * c.w, c.w)
        }
    }

    // A rounded ring inside the quad: the keyboard's focus ring around a
    // card, `width` px wide with `radius` px corners.
    set_type_default() do #(DrawShellRing::script_shader(vm)) {
        ..mod.draw.DrawQuad
        color: #ffffff
        radius: 12.0
        width: 2.0
        pixel: fn() {
            let sdf = Sdf2d.viewport(self.pos * self.rect_size)
            let h = self.width * 0.5
            sdf.box(h, h, self.rect_size.x - self.width, self.rect_size.y - self.width, self.radius)
            if self.width > 0.0 {
                sdf.stroke(self.color, self.width)
            } else {
                sdf.fill(self.color)
            }
            return sdf.result
        }
    }

    // Liquid Glass: `AppleGlassRoundedView`'s material (widgets/src/
    // gauss_view.rs) on an immediate-mode quad. The pyramid textures and
    // the material-wide uniforms are bound by `ShellDraw::bind_snapshot`; the
    // per-surface values (tint, border, radius, shadow) are the Rust
    // struct's instance fields, set per draw. No press ripple: nothing
    // here animates, and nothing reads draw_pass.time.
    set_type_default() do #(DrawShellGlass::script_shader(vm)) {
        ..mod.draw.DrawQuad
        tint_color: #f8fbff0f
        border_color: #ffffff8c
        border_width: 1.0
        corner_radius: 6.0
        shadow_color: #00000070
        shadow_radius: 0.0
        shadow_offset_y: 0.0
        fallback_color: #334156
        specular_strength: 0.22
        noise_strength: 0.004
        opacity: 1.0

        scene_texture: texture_2d(float)
        mip0_texture: texture_2d(float)
        mip1_texture: texture_2d(float)
        mip2_texture: texture_2d(float)
        mip3_texture: texture_2d(float)
        mip4_texture: texture_2d(float)
        mip5_texture: texture_2d(float)
        has_gauss: uniform(0.0)
        source_size: uniform(vec2(1.0, 1.0))
        source_y_flip: uniform(0.0)
        blur_level: uniform(5.2)
        lensing_effect: uniform(0.94)
        lensing_strength: uniform(28.0)
        lensing_width: uniform(20.0)
        diffraction_strength: uniform(4.4)

        rect_size2: varying(vec2(0.0))
        rect_size3: varying(vec2(0.0))
        rect_pos2: varying(vec2(0.0))
        rect_shift: varying(vec2(0.0))
        sdf_rect_pos: varying(vec2(0.0))
        sdf_rect_size: varying(vec2(0.0))

        vertex: fn() {
            let shadow_offset = vec2(0.0, self.shadow_offset_y)
            let min_offset = min(shadow_offset, vec2(0.0, 0.0))
            self.rect_size2 = self.rect_size + 2.0 * vec2(self.shadow_radius)
            self.rect_size3 = self.rect_size2 + abs(shadow_offset)
            self.rect_pos2 = self.rect_pos - vec2(self.shadow_radius) + min_offset
            self.sdf_rect_size = self.rect_size2 - vec2(self.shadow_radius * 2.0 + self.border_width * 2.0)
            self.sdf_rect_pos = -min_offset + vec2(self.border_width + self.shadow_radius)
            self.rect_shift = -min_offset
            return self.clip_and_transform_vertex(self.rect_pos2, self.rect_size3)
        }

        bicubic_h: fn(uv: vec2, size: vec2) -> vec4 {
            let tc = uv * size - 0.5
            let f = fract(tc)
            let tc0 = floor(tc)
            let f2 = f * f
            let f3 = f2 * f
            let omf = 1.0 - f
            let w1 = (f3 * 3.0 - f2 * 6.0 + 4.0) / 6.0
            let g0 = omf * omf * omf / 6.0 + w1
            let h0 = clamp((tc0 - 0.5 + w1 / g0) / size, vec2(0.0, 0.0), vec2(1.0, 1.0))
            let h1 = clamp((tc0 + 1.5 + (f3 / 6.0) / (1.0 - g0)) / size, vec2(0.0, 0.0), vec2(1.0, 1.0))
            return vec4(h0.x, h0.y, h1.x, h1.y)
        }

        bicubic_g0: fn(uv: vec2, size: vec2) -> vec2 {
            let f = fract(uv * size - 0.5)
            let f2 = f * f
            let omf = 1.0 - f
            return omf * omf * omf / 6.0 + (f2 * f * 3.0 - f2 * 6.0 + 4.0) / 6.0
        }

        sample_level: fn(level: float, uv: vec2) -> vec4 {
            let source_uv = vec2(uv.x, mix(uv.y, 1.0 - uv.y, self.source_y_flip))
            let safe_uv = clamp(source_uv, vec2(0.0, 0.0), vec2(1.0, 1.0))
            if level < 0.5 {
                return self.scene_texture.sample_as_bgra(safe_uv)
            }
            if level < 1.5 {
                let size = max(self.mip0_texture.size(), vec2(1.0, 1.0))
                let h = self.bicubic_h(safe_uv, size)
                let g0 = self.bicubic_g0(safe_uv, size)
                let g1 = 1.0 - g0
                return self.mip0_texture.sample_as_bgra(vec2(h.x, h.y)) * (g0.x * g0.y)
                    + self.mip0_texture.sample_as_bgra(vec2(h.z, h.y)) * (g1.x * g0.y)
                    + self.mip0_texture.sample_as_bgra(vec2(h.x, h.w)) * (g0.x * g1.y)
                    + self.mip0_texture.sample_as_bgra(vec2(h.z, h.w)) * (g1.x * g1.y)
            }
            if level < 2.5 {
                let size = max(self.mip1_texture.size(), vec2(1.0, 1.0))
                let h = self.bicubic_h(safe_uv, size)
                let g0 = self.bicubic_g0(safe_uv, size)
                let g1 = 1.0 - g0
                return self.mip1_texture.sample_as_bgra(vec2(h.x, h.y)) * (g0.x * g0.y)
                    + self.mip1_texture.sample_as_bgra(vec2(h.z, h.y)) * (g1.x * g0.y)
                    + self.mip1_texture.sample_as_bgra(vec2(h.x, h.w)) * (g0.x * g1.y)
                    + self.mip1_texture.sample_as_bgra(vec2(h.z, h.w)) * (g1.x * g1.y)
            }
            if level < 3.5 {
                let size = max(self.mip2_texture.size(), vec2(1.0, 1.0))
                let h = self.bicubic_h(safe_uv, size)
                let g0 = self.bicubic_g0(safe_uv, size)
                let g1 = 1.0 - g0
                return self.mip2_texture.sample_as_bgra(vec2(h.x, h.y)) * (g0.x * g0.y)
                    + self.mip2_texture.sample_as_bgra(vec2(h.z, h.y)) * (g1.x * g0.y)
                    + self.mip2_texture.sample_as_bgra(vec2(h.x, h.w)) * (g0.x * g1.y)
                    + self.mip2_texture.sample_as_bgra(vec2(h.z, h.w)) * (g1.x * g1.y)
            }
            if level < 4.5 {
                let size = max(self.mip3_texture.size(), vec2(1.0, 1.0))
                let h = self.bicubic_h(safe_uv, size)
                let g0 = self.bicubic_g0(safe_uv, size)
                let g1 = 1.0 - g0
                return self.mip3_texture.sample_as_bgra(vec2(h.x, h.y)) * (g0.x * g0.y)
                    + self.mip3_texture.sample_as_bgra(vec2(h.z, h.y)) * (g1.x * g0.y)
                    + self.mip3_texture.sample_as_bgra(vec2(h.x, h.w)) * (g0.x * g1.y)
                    + self.mip3_texture.sample_as_bgra(vec2(h.z, h.w)) * (g1.x * g1.y)
            }
            if level < 5.5 {
                let size = max(self.mip4_texture.size(), vec2(1.0, 1.0))
                let h = self.bicubic_h(safe_uv, size)
                let g0 = self.bicubic_g0(safe_uv, size)
                let g1 = 1.0 - g0
                return self.mip4_texture.sample_as_bgra(vec2(h.x, h.y)) * (g0.x * g0.y)
                    + self.mip4_texture.sample_as_bgra(vec2(h.z, h.y)) * (g1.x * g0.y)
                    + self.mip4_texture.sample_as_bgra(vec2(h.x, h.w)) * (g0.x * g1.y)
                    + self.mip4_texture.sample_as_bgra(vec2(h.z, h.w)) * (g1.x * g1.y)
            }
            let size = max(self.mip5_texture.size(), vec2(1.0, 1.0))
            let h = self.bicubic_h(safe_uv, size)
            let g0 = self.bicubic_g0(safe_uv, size)
            let g1 = 1.0 - g0
            return self.mip5_texture.sample_as_bgra(vec2(h.x, h.y)) * (g0.x * g0.y)
                + self.mip5_texture.sample_as_bgra(vec2(h.z, h.y)) * (g1.x * g0.y)
                + self.mip5_texture.sample_as_bgra(vec2(h.x, h.w)) * (g0.x * g1.y)
                + self.mip5_texture.sample_as_bgra(vec2(h.z, h.w)) * (g1.x * g1.y)
        }

        sample_blur: fn(level: float, uv: vec2) -> vec4 {
            let safe_level = clamp(level, 0.0, 6.0)
            if safe_level >= 5.999 {
                return self.sample_level(6.0, uv)
            }
            let base_level = floor(safe_level)
            let t = safe_level - base_level
            let l1 = base_level
            let l2 = min(base_level + 1.0, 6.0)
            let blend = t * t * (3.0 - 2.0 * t)
            let c1 = self.sample_level(l1, uv)
            let c2 = self.sample_level(l2, uv)
            return c1.mix(c2, blend)
        }

        sample_gauss: fn(uv: vec2) -> vec4 {
            return self.sample_blur(self.blur_level, uv)
        }

        rounded_edge_normal: fn(shape: float) -> vec2 {
            let gradient = vec2(dFdx(shape), dFdy(shape))
            if length(gradient) > 0.00001 {
                return normalize(gradient)
            }
            return vec2(0.0, 1.0)
        }

        eff_lensing_width: fn() -> float {
            let cap = max(min(self.sdf_rect_size.x, self.sdf_rect_size.y) * 0.35, 1.0)
            return min(max(self.lensing_width, 1.0), cap)
        }

        eff_lensing_scale: fn() -> float {
            return self.eff_lensing_width() / max(self.lensing_width, 1.0)
        }

        rounded_edge_lens: fn(shape: float) -> float {
            let edge = clamp(1.0 - abs(shape) / self.eff_lensing_width(), 0.0, 1.0)
            return pow(edge, 1.45) * clamp(self.lensing_effect, 0.0, 1.0)
        }

        pixel: fn() {
            let sdf = Sdf2d.viewport(self.pos * self.rect_size3)
            sdf.box(
                self.sdf_rect_pos.x
                self.sdf_rect_pos.y
                self.sdf_rect_size.x
                self.sdf_rect_size.y
                max(1.0, self.corner_radius)
            )
            if self.shadow_radius > 0.0 && sdf.shape > -1.0 {
                let m = self.shadow_radius
                let o = vec2(0.0, self.shadow_offset_y) + self.rect_shift
                let v = GaussShadow.rounded_box_shadow(
                    vec2(m) + o
                    self.rect_size2 + o
                    self.pos * (self.rect_size3 + vec2(m))
                    self.shadow_radius * 0.5
                    self.corner_radius * 2.0
                )
                sdf.clear(vec4(self.shadow_color.rgb, self.shadow_color.w * v))
            }

            let screen_pos = self.rect_pos2 + self.pos * self.rect_size3
            let src = max(self.source_size, vec2(1.0, 1.0))
            let uv = screen_pos / src
            let lens = self.rounded_edge_lens(sdf.shape)
            let normal = self.rounded_edge_normal(sdf.shape)
            let base_offset = normal * (lens * self.lensing_strength * self.eff_lensing_scale()) / src
            let color_offset = normal * (lens * self.diffraction_strength) / src
            let uv_g = clamp(uv + base_offset, vec2(0.0, 0.0), vec2(1.0, 1.0))
            let uv_r = clamp(uv_g + color_offset, vec2(0.0, 0.0), vec2(1.0, 1.0))
            let uv_b = clamp(uv_g - color_offset, vec2(0.0, 0.0), vec2(1.0, 1.0))
            // The three channel taps from one sample_gauss call site: each
            // inlined call is compiled again (the blur is a bicubic mip read),
            // and three made this program ~0.65 s to compile on Adreno 630.
            // Without diffraction the taps coincide, so one read serves all.
            let taps = if self.diffraction_strength > 0.0 {3.0} else {1.0}
            var refracted = vec4(0.0, 0.0, 0.0, 1.0)
            var tap = 0.0
            loop {
                if tap >= taps { break }
                let tap_uv = if taps < 1.5 {uv_g} else if tap < 0.5 {uv_r} else if tap < 1.5 {uv_g} else {uv_b}
                let s = self.sample_gauss(tap_uv)
                if taps < 1.5 {
                    refracted = vec4(s.r, s.g, s.b, 1.0)
                } else if tap < 0.5 {
                    refracted = vec4(s.r, refracted.g, refracted.b, 1.0)
                } else if tap < 1.5 {
                    refracted = vec4(refracted.r, s.g, refracted.b, 1.0)
                } else {
                    refracted = vec4(refracted.r, refracted.g, s.b, 1.0)
                }
                tap = tap + 1.0
            }
            let fallback = vec4(self.fallback_color.rgb, 1.0)
            let base = fallback.mix(refracted, self.has_gauss)

            let material = base.rgb.mix(self.tint_color.rgb, self.tint_color.w)
            let edge_uv = abs(self.pos * 2.0 - 1.0)
            let edge_gradient = clamp((edge_uv.x + edge_uv.y) * 0.5, 0.0, 1.0)
            let sparkle = lens * self.diffraction_strength * 0.004
            let highlight = self.specular_strength * (0.45 * edge_gradient + 0.55 * lens + 0.30 * (1.0 - self.pos.y))
            // Static de-banding grain, hashed from screen position only.
            let noise = (Math.random_2d(screen_pos) - 0.5) * self.noise_strength
            sdf.fill_keep(vec4(material + highlight + sparkle + noise, 1.0))
            if self.border_width > 0.0 {
                sdf.stroke(self.border_color, self.border_width)
            }
            // Premultiplied, so one multiply fades shadow, fill and ring
            // together (a window's popin, a style tween's crossfade).
            return sdf.result * self.opacity
        }
    }

    // ------------------------------------------------------------------
    // The token object. THE contract: everything below reads
    // `mod.wm_theme.shell`, and nothing at runtime reads an omarchy file.
    // Registering it as a type default means every `#[live] tokens:
    // ShellTokens` field in every surface is themed without repeating this.
    //
    // Each section type is registered first: a `#[live]` field of an
    // unregistered struct type has no default object, and merging into it
    // fails with "field ... not found in type-check and has no default".
    // ------------------------------------------------------------------
    set_type_default() do #(BarTokens::script_component(vm)) {}
    set_type_default() do #(SurfaceTokens::script_component(vm)) {}
    set_type_default() do #(NotificationTokens::script_component(vm)) {}
    set_type_default() do #(MenuTokens::script_component(vm)) {}
    set_type_default() do #(ControlTokens::script_component(vm)) {}
    set_type_default() do #(SpacingTokens::script_component(vm)) {}
    set_type_default() do #(FontTokens::script_component(vm)) {}
    set_type_default() do #(ShellIcons::script_component(vm)) {}

    set_type_default() do #(ShellTokens::script_component(vm)) {
        corner_radius: mod.wm_theme.shell.corner_radius
        bar +: {
            background: mod.wm_theme.shell.bar.background
            background_alpha: mod.wm_theme.shell.bar.background_alpha
            text: mod.wm_theme.shell.bar.text
            active: mod.wm_theme.shell.bar.active
            size_horizontal: mod.wm_theme.shell.bar.size_horizontal
            size_vertical: mod.wm_theme.shell.bar.size_vertical
            icon_slot: mod.wm_theme.shell.bar.icon_slot
            icon_canvas: mod.wm_theme.shell.bar.icon_canvas
            icon_font: mod.wm_theme.shell.bar.icon_font
            status_slot: mod.wm_theme.shell.bar.status_slot
        }
        popups +: {
            background: mod.wm_theme.shell.popups.background
            background_alpha: mod.wm_theme.shell.popups.background_alpha
            text: mod.wm_theme.shell.popups.text
            border: mod.wm_theme.shell.popups.border
            border_end: mod.wm_theme.shell.popups.border_end
            border_angle: mod.wm_theme.shell.popups.border_angle
            border_alpha: mod.wm_theme.shell.popups.border_alpha
            border_width: mod.wm_theme.shell.popups.border_width
        }
        tooltip +: {
            background: mod.wm_theme.shell.tooltip.background
            background_alpha: mod.wm_theme.shell.tooltip.background_alpha
            text: mod.wm_theme.shell.tooltip.text
            border: mod.wm_theme.shell.tooltip.border
            border_end: mod.wm_theme.shell.tooltip.border_end
            border_angle: mod.wm_theme.shell.tooltip.border_angle
            border_alpha: mod.wm_theme.shell.tooltip.border_alpha
            border_width: mod.wm_theme.shell.tooltip.border_width
        }
        notifications +: {
            countdown: mod.wm_theme.shell.notifications.countdown
            surface +: {
                background: mod.wm_theme.shell.notifications.background
                background_alpha: mod.wm_theme.shell.notifications.background_alpha
                text: mod.wm_theme.shell.notifications.text
                border: mod.wm_theme.shell.notifications.border
                border_end: mod.wm_theme.shell.notifications.border_end
                border_angle: mod.wm_theme.shell.notifications.border_angle
                border_alpha: mod.wm_theme.shell.notifications.border_alpha
                border_width: mod.wm_theme.shell.notifications.border_width
            }
        }
        menu +: {
            scrim: mod.wm_theme.shell.menu.scrim
            scrim_alpha: mod.wm_theme.shell.menu.scrim_alpha
            selected_background: mod.wm_theme.shell.menu.selected_background
            selected_background_alpha: mod.wm_theme.shell.menu.selected_background_alpha
            selected_text: mod.wm_theme.shell.menu.selected_text
            selected_border: mod.wm_theme.shell.menu.selected_border
            selected_border_alpha: mod.wm_theme.shell.menu.selected_border_alpha
            surface +: {
                background: mod.wm_theme.shell.menu.background
                background_alpha: mod.wm_theme.shell.menu.background_alpha
                text: mod.wm_theme.shell.menu.text
                border: mod.wm_theme.shell.menu.border
                border_end: mod.wm_theme.shell.menu.border_end
                border_angle: mod.wm_theme.shell.menu.border_angle
                border_alpha: mod.wm_theme.shell.menu.border_alpha
                border_width: mod.wm_theme.shell.menu.border_width
            }
        }
        launcher +: {
            scrim: mod.wm_theme.shell.launcher.scrim
            scrim_alpha: mod.wm_theme.shell.launcher.scrim_alpha
            selected_background: mod.wm_theme.shell.launcher.selected_background
            selected_background_alpha: mod.wm_theme.shell.launcher.selected_background_alpha
            selected_text: mod.wm_theme.shell.launcher.selected_text
            selected_border: mod.wm_theme.shell.launcher.selected_border
            selected_border_alpha: mod.wm_theme.shell.launcher.selected_border_alpha
            surface +: {
                background: mod.wm_theme.shell.launcher.background
                background_alpha: mod.wm_theme.shell.launcher.background_alpha
                text: mod.wm_theme.shell.launcher.text
                border: mod.wm_theme.shell.launcher.border
                border_end: mod.wm_theme.shell.launcher.border_end
                border_angle: mod.wm_theme.shell.launcher.border_angle
                border_alpha: mod.wm_theme.shell.launcher.border_alpha
                border_width: mod.wm_theme.shell.launcher.border_width
            }
        }
        controls +: {
            normal_color: mod.wm_theme.shell.controls.normal_color
            normal_fill_alpha: mod.wm_theme.shell.controls.normal_fill_alpha
            normal_border: mod.wm_theme.shell.controls.normal_border
            normal_border_width: mod.wm_theme.shell.controls.normal_border_width
            normal_border_alpha: mod.wm_theme.shell.controls.normal_border_alpha
            hover_color: mod.wm_theme.shell.controls.hover_color
            hover_fill_alpha: mod.wm_theme.shell.controls.hover_fill_alpha
            hover_border: mod.wm_theme.shell.controls.hover_border
            hover_border_width: mod.wm_theme.shell.controls.hover_border_width
            hover_border_alpha: mod.wm_theme.shell.controls.hover_border_alpha
            focus_color: mod.wm_theme.shell.controls.focus_color
            focus_fill_alpha: mod.wm_theme.shell.controls.focus_fill_alpha
            focus_border: mod.wm_theme.shell.controls.focus_border
            focus_border_width: mod.wm_theme.shell.controls.focus_border_width
            focus_border_alpha: mod.wm_theme.shell.controls.focus_border_alpha
            selected_color: mod.wm_theme.shell.controls.selected_color
            selected_fill_alpha: mod.wm_theme.shell.controls.selected_fill_alpha
            selected_border: mod.wm_theme.shell.controls.selected_border
            selected_border_width: mod.wm_theme.shell.controls.selected_border_width
            selected_border_alpha: mod.wm_theme.shell.controls.selected_border_alpha
            pressed_fill_alpha: mod.wm_theme.shell.controls.pressed_fill_alpha
            selection_fill_alpha: mod.wm_theme.shell.controls.selection_fill_alpha
        }
        spacing +: {
            xxs: mod.wm_theme.shell.spacing.xxs
            xs: mod.wm_theme.shell.spacing.xs
            sm: mod.wm_theme.shell.spacing.sm
            md: mod.wm_theme.shell.spacing.md
            lg: mod.wm_theme.shell.spacing.lg
            xl: mod.wm_theme.shell.spacing.xl
            xxl: mod.wm_theme.shell.spacing.xxl
            xxxl: mod.wm_theme.shell.spacing.xxxl
            huge: mod.wm_theme.shell.spacing.huge
            control_gap: mod.wm_theme.shell.spacing.control_gap
            control_padding_x: mod.wm_theme.shell.spacing.control_padding_x
            control_padding_y: mod.wm_theme.shell.spacing.control_padding_y
            input_padding_y: mod.wm_theme.shell.spacing.input_padding_y
            control_height: mod.wm_theme.shell.spacing.control_height
            popup_row_height: mod.wm_theme.shell.spacing.popup_row_height
            dropdown_width: mod.wm_theme.shell.spacing.dropdown_width
            searchable_dropdown_width: mod.wm_theme.shell.spacing.searchable_dropdown_width
            number_field_width: mod.wm_theme.shell.spacing.number_field_width
            searchable_popup_min_height: mod.wm_theme.shell.spacing.searchable_popup_min_height
            row_gap: mod.wm_theme.shell.spacing.row_gap
            row_padding_x: mod.wm_theme.shell.spacing.row_padding_x
            label_gap: mod.wm_theme.shell.spacing.label_gap
            panel_gap: mod.wm_theme.shell.spacing.panel_gap
            panel_padding: mod.wm_theme.shell.spacing.panel_padding
            popup_padding: mod.wm_theme.shell.spacing.popup_padding
            gaps_out: mod.wm_theme.shell.spacing.gaps_out
        }
        font +: {
            base_size: mod.wm_theme.shell.font.base_size
            caption: mod.wm_theme.shell.font.caption
            body_small: mod.wm_theme.shell.font.body_small
            body: mod.wm_theme.shell.font.body
            subtitle: mod.wm_theme.shell.font.subtitle
            title: mod.wm_theme.shell.font.title
            heading: mod.wm_theme.shell.font.heading
            display: mod.wm_theme.shell.font.display
            display_large: mod.wm_theme.shell.font.display_large
            icon_small: mod.wm_theme.shell.font.icon_small
            icon: mod.wm_theme.shell.font.icon
            icon_large: mod.wm_theme.shell.font.icon_large
        }
    }

    // ------------------------------------------------------------------
    // The kit. Its text follows the theme, as every app's does: the theme's
    // regular and bold roles (makepad's font policy: IBM Plex Sans, LXGW
    // WenKai for CJK, Noto Color Emoji, unless a style names its own), and
    // its code role for code (`ShellDraw::with_code`).
    // ------------------------------------------------------------------
    set_type_default() do #(ShellDraw::script_component(vm)) {
        fill +: {}
        chrome +: {}
        glass +: {}
        text +: {
            text_style: theme.font_regular{font_size: 9.0 line_spacing: 1.2}
            color: #ffffff
        }
        text_bold +: {
            text_style: theme.font_bold{font_size: 9.0 line_spacing: 1.2}
            color: #ffffff
        }
        text_code +: {
            text_style: theme.font_code{font_size: 9.0 line_spacing: 1.2}
            color: #ffffff
        }
        icons +: {
            menu +: {svg: crate_resource("self:resources/icons/menu.svg")}
            dot +: {svg: crate_resource("self:resources/icons/dot.svg")}
            octopus +: {svg: crate_resource("self:resources/icons/octopus.svg")}
            sparkle +: {svg: crate_resource("self:resources/icons/sparkle.svg")}
            volume_0 +: {svg: crate_resource("self:resources/icons/volume-0.svg")}
            volume_1 +: {svg: crate_resource("self:resources/icons/volume-1.svg")}
            volume_2 +: {svg: crate_resource("self:resources/icons/volume-2.svg")}
            volume_3 +: {svg: crate_resource("self:resources/icons/volume-3.svg")}
            mic +: {svg: crate_resource("self:resources/icons/mic.svg")}
            mic_off +: {svg: crate_resource("self:resources/icons/mic-off.svg")}
            brightness +: {svg: crate_resource("self:resources/icons/brightness.svg")}
            bluetooth +: {svg: crate_resource("self:resources/icons/bluetooth.svg")}
            bluetooth_off +: {svg: crate_resource("self:resources/icons/bluetooth-off.svg")}
            wifi +: {svg: crate_resource("self:resources/icons/wifi.svg")}
            wifi_off +: {svg: crate_resource("self:resources/icons/wifi-off.svg")}
            wifi_arcs +: {svg: crate_resource("self:resources/icons/wifi-arcs.svg")}
            wifi_arcs_off +: {svg: crate_resource("self:resources/icons/wifi-arcs-off.svg")}
            monitor +: {svg: crate_resource("self:resources/icons/monitor.svg")}
            battery +: {svg: crate_resource("self:resources/icons/battery.svg")}
            bolt +: {svg: crate_resource("self:resources/icons/bolt.svg")}
            power +: {svg: crate_resource("self:resources/icons/power.svg")}
            calendar +: {svg: crate_resource("self:resources/icons/calendar.svg")}
            keyboard +: {svg: crate_resource("self:resources/icons/keyboard.svg")}
            refresh +: {svg: crate_resource("self:resources/icons/refresh.svg")}
            bell +: {svg: crate_resource("self:resources/icons/bell.svg")}
            bell_off +: {svg: crate_resource("self:resources/icons/bell-off.svg")}
            moon +: {svg: crate_resource("self:resources/icons/moon.svg")}
            record +: {svg: crate_resource("self:resources/icons/record.svg")}
            chevron_left +: {svg: crate_resource("self:resources/icons/chevron-left.svg")}
            chevron_right +: {svg: crate_resource("self:resources/icons/chevron-right.svg")}
            chevron_down +: {svg: crate_resource("self:resources/icons/chevron-down.svg")}
            chevron_up +: {svg: crate_resource("self:resources/icons/chevron-up.svg")}
            check +: {svg: crate_resource("self:resources/icons/check.svg")}
            copy +: {svg: crate_resource("self:resources/icons/copy.svg")}
            close +: {svg: crate_resource("self:resources/icons/close.svg")}
            search +: {svg: crate_resource("self:resources/icons/search.svg")}
            cpu +: {svg: crate_resource("self:resources/icons/cpu.svg")}
            globe +: {svg: crate_resource("self:resources/icons/globe.svg")}
            play +: {svg: crate_resource("self:resources/icons/play.svg")}
            shirt +: {svg: crate_resource("self:resources/icons/shirt.svg")}
            settings_gear +: {svg: crate_resource("self:resources/icons/gear.svg")}
            settings_sun +: {svg: crate_resource("self:resources/icons/sun.svg")}
            settings_key +: {svg: crate_resource("self:resources/icons/key.svg")}
            pulse +: {svg: crate_resource("self:resources/icons/pulse.svg")}
            photo +: {svg: crate_resource("self:resources/icons/photo.svg")}
            control_center +: {svg: crate_resource("self:resources/icons/controls.svg")}
            point_right +: {svg: crate_resource("self:resources/icons/point-right.svg")}
            point_left +: {svg: crate_resource("self:resources/icons/point-left.svg")}
            window_min +: {svg: crate_resource("self:resources/icons/window-min.svg")}
            window_max +: {svg: crate_resource("self:resources/icons/window-max.svg")}
            window_restore +: {svg: crate_resource("self:resources/icons/window-restore.svg")}
            speaker +: {svg: crate_resource("self:resources/icons/speaker.svg")}
            headphone +: {svg: crate_resource("self:resources/icons/headphone.svg")}
            lock +: {svg: crate_resource("self:resources/icons/lock.svg")}
        }
    }
}

#[derive(Script, ScriptHook)]
#[repr(C)]
pub struct DrawShellFill {
    #[deref]
    draw_super: DrawQuad,
    #[live]
    pub color: Vec4f,
}

#[derive(Script, ScriptHook)]
#[repr(C)]
pub struct DrawShellChrome {
    #[deref]
    draw_super: DrawQuad,
    #[live]
    pub color: Vec4f,
    #[live]
    pub border_color: Vec4f,
    #[live]
    pub border_color_end: Vec4f,
    #[live(0.0)]
    pub border_angle: f32,
    #[live(1.0)]
    pub border_width: f32,
}

/// A rounded ring ([`ShellDraw::focus_ring`]).
#[derive(Script, ScriptHook)]
#[repr(C)]
pub struct DrawShellRing {
    #[deref]
    draw_super: DrawQuad,
    #[live]
    pub color: Vec4f,
    #[live(12.0)]
    pub radius: f32,
    #[live(2.0)]
    pub width: f32,
}

/// The glass card. Instance fields are per draw (`ShellDraw::glass_rect`
/// fills them from the material); the pyramid textures and material-wide
/// uniforms are bound once per surface (`ShellDraw::bind_snapshot`). Colours
/// carry their alpha in `w`.
#[derive(Script, ScriptHook)]
#[repr(C)]
pub struct DrawShellGlass {
    #[deref]
    draw_super: DrawQuad,
    #[live]
    pub tint_color: Vec4f,
    #[live]
    pub border_color: Vec4f,
    #[live(1.0)]
    pub border_width: f32,
    /// Sdf2d half-radius.
    #[live(6.0)]
    pub corner_radius: f32,
    #[live]
    pub shadow_color: Vec4f,
    #[live(0.0)]
    pub shadow_radius: f32,
    #[live(0.0)]
    pub shadow_offset_y: f32,
    #[live]
    pub fallback_color: Vec4f,
    #[live(0.22)]
    pub specular_strength: f32,
    #[live(0.004)]
    pub noise_strength: f32,
    /// Whole-quad fade, 1 = as the material says.
    #[live(1.0)]
    pub opacity: f32,
}

/// Our own SVGs on `DrawVector` — omarchy draws Nerd-Font glyphs, we draw
/// vectors (never an SDF icon shader).
#[derive(Script, ScriptHook)]
pub struct ShellIcons {
    #[live]
    pub menu: DrawSvg,
    #[live]
    pub dot: DrawSvg,
    // The OctoSense mark: the logo's octopus silhouette (mobile_octopus.rs).
    #[live]
    pub octopus: DrawSvg,
    #[live]
    pub sparkle: DrawSvg,
    #[live]
    pub volume_0: DrawSvg,
    #[live]
    pub volume_1: DrawSvg,
    #[live]
    pub volume_2: DrawSvg,
    #[live]
    pub volume_3: DrawSvg,
    #[live]
    pub mic: DrawSvg,
    #[live]
    pub mic_off: DrawSvg,
    #[live]
    pub brightness: DrawSvg,
    #[live]
    pub bluetooth: DrawSvg,
    #[live]
    pub bluetooth_off: DrawSvg,
    #[live]
    pub wifi: DrawSvg,
    #[live]
    pub wifi_off: DrawSvg,
    #[live]
    pub wifi_arcs: DrawSvg,
    #[live]
    pub wifi_arcs_off: DrawSvg,
    #[live]
    pub monitor: DrawSvg,
    #[live]
    pub battery: DrawSvg,
    #[live]
    pub bolt: DrawSvg,
    #[live]
    pub power: DrawSvg,
    #[live]
    pub calendar: DrawSvg,
    #[live]
    pub keyboard: DrawSvg,
    #[live]
    pub refresh: DrawSvg,
    #[live]
    pub bell: DrawSvg,
    #[live]
    pub bell_off: DrawSvg,
    #[live]
    pub moon: DrawSvg,
    #[live]
    pub record: DrawSvg,
    #[live]
    pub chevron_left: DrawSvg,
    #[live]
    pub chevron_right: DrawSvg,
    #[live]
    pub chevron_down: DrawSvg,
    #[live]
    pub chevron_up: DrawSvg,
    #[live]
    pub check: DrawSvg,
    #[live]
    pub copy: DrawSvg,
    #[live]
    pub close: DrawSvg,
    #[live]
    pub search: DrawSvg,
    #[live]
    pub cpu: DrawSvg,
    #[live]
    pub globe: DrawSvg,
    #[live]
    pub play: DrawSvg,
    #[live]
    pub shirt: DrawSvg,
    #[live]
    pub settings_gear: DrawSvg,
    #[live]
    pub settings_sun: DrawSvg,
    #[live]
    pub settings_key: DrawSvg,
    #[live]
    pub pulse: DrawSvg,
    #[live]
    pub photo: DrawSvg,
    #[live]
    pub control_center: DrawSvg,
    #[live]
    pub point_right: DrawSvg,
    #[live]
    pub point_left: DrawSvg,
    #[live]
    pub window_min: DrawSvg,
    #[live]
    pub window_max: DrawSvg,
    #[live]
    pub window_restore: DrawSvg,
    #[live]
    pub speaker: DrawSvg,
    #[live]
    pub headphone: DrawSvg,
    #[live]
    pub lock: DrawSvg,
}

/// Which glyph a module wants. Named for what it MEANS, so the bar can
/// pick a battery level or a volume step without knowing about files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ico {
    Menu,
    Dot,
    Octopus,
    Sparkle,
    Volume0,
    Volume1,
    Volume2,
    Volume3,
    Mic,
    MicOff,
    Brightness,
    Bluetooth,
    BluetoothOff,
    Wifi,
    WifiOff,
    /// A Mac's Wi-Fi: two arcs over a fan, as its menu bar and Control Center draw it.
    WifiArcs,
    WifiArcsOff,
    Monitor,
    Battery,
    Bolt,
    Power,
    Calendar,
    Keyboard,
    Refresh,
    Bell,
    BellOff,
    Moon,
    Record,
    ChevronLeft,
    ChevronRight,
    ChevronDown,
    ChevronUp,
    Check,
    Copy,
    Close,
    Search,
    Cpu,
    Speaker,
    Headphone,
    Lock,
    Globe,
    Play,
    Shirt,
    Pulse,
    Photo,
    /// System Settings' General, Appearance and Keyboard panes, as its sidebar draws them.
    Gear,
    Sun,
    Key,
    /// A Mac's Control Center: two switches.
    Controls,
    /// Help's arrow at a menu item it found, from its left or its right.
    PointRight,
    PointLeft,
    WindowMin,
    WindowMax,
    WindowRestore,
}

impl ShellIcons {
    fn get(&mut self, ico: Ico) -> &mut DrawSvg {
        match ico {
            Ico::Menu => &mut self.menu,
            Ico::Dot => &mut self.dot,
            Ico::Octopus => &mut self.octopus,
            Ico::Sparkle => &mut self.sparkle,
            Ico::Volume0 => &mut self.volume_0,
            Ico::Volume1 => &mut self.volume_1,
            Ico::Volume2 => &mut self.volume_2,
            Ico::Volume3 => &mut self.volume_3,
            Ico::Mic => &mut self.mic,
            Ico::MicOff => &mut self.mic_off,
            Ico::Brightness => &mut self.brightness,
            Ico::Bluetooth => &mut self.bluetooth,
            Ico::BluetoothOff => &mut self.bluetooth_off,
            Ico::Wifi => &mut self.wifi,
            Ico::WifiOff => &mut self.wifi_off,
            Ico::WifiArcs => &mut self.wifi_arcs,
            Ico::WifiArcsOff => &mut self.wifi_arcs_off,
            Ico::Monitor => &mut self.monitor,
            Ico::Battery => &mut self.battery,
            Ico::Bolt => &mut self.bolt,
            Ico::Power => &mut self.power,
            Ico::Calendar => &mut self.calendar,
            Ico::Keyboard => &mut self.keyboard,
            Ico::Refresh => &mut self.refresh,
            Ico::Bell => &mut self.bell,
            Ico::BellOff => &mut self.bell_off,
            Ico::Moon => &mut self.moon,
            Ico::Record => &mut self.record,
            Ico::ChevronLeft => &mut self.chevron_left,
            Ico::ChevronRight => &mut self.chevron_right,
            Ico::ChevronDown => &mut self.chevron_down,
            Ico::ChevronUp => &mut self.chevron_up,
            Ico::Check => &mut self.check,
            Ico::Copy => &mut self.copy,
            Ico::Close => &mut self.close,
            Ico::Search => &mut self.search,
            Ico::Cpu => &mut self.cpu,
            Ico::Globe => &mut self.globe,
            Ico::Play => &mut self.play,
            Ico::Shirt => &mut self.shirt,
            Ico::Gear => &mut self.settings_gear,
            Ico::Sun => &mut self.settings_sun,
            Ico::Key => &mut self.settings_key,
            Ico::Pulse => &mut self.pulse,
            Ico::Photo => &mut self.photo,
            Ico::Controls => &mut self.control_center,
            Ico::PointRight => &mut self.point_right,
            Ico::PointLeft => &mut self.point_left,
            Ico::WindowMin => &mut self.window_min,
            Ico::WindowMax => &mut self.window_max,
            Ico::WindowRestore => &mut self.window_restore,
            Ico::Speaker => &mut self.speaker,
            Ico::Headphone => &mut self.headphone,
            Ico::Lock => &mut self.lock,
        }
    }
}

/// Where a label's text went: its layout, origin and scale, what makepad's
/// `TextFlow` hands its `SelectionTracker` for a run it draws, so a surface
/// drawn with this kit selects text the same way ([`ShellDraw::label_traced`]).
pub struct Trace {
    pub laidout: std::rc::Rc<makepad_widgets::makepad_draw::text::layouter::LaidoutText>,
    pub origin: Vec2d,
    pub font_scale: f32,
}

/// Whether the shell's surfaces keep still: `OCTOSENSE_REDUCE_MOTION`
/// (anything but `0`) turns their slides off.
pub fn reduce_motion() -> bool {
    static REDUCE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *REDUCE.get_or_init(|| std::env::var("OCTOSENSE_REDUCE_MOTION").is_ok_and(|v| !v.is_empty() && v != "0"))
}

/// How far a surface is from its place `t` of the way through a slide of
/// `distance` (an ease-out: fast at first, settling at the end); 0 once it
/// is there, and always with reduced motion.
pub fn slide(t: f64, distance: f64) -> f64 {
    if reduce_motion() || t >= 1.0 {
        return 0.0;
    }
    let t = t.clamp(0.0, 1.0);
    (1.0 - t).powi(3) * distance
}

/// Horizontal placement of a label inside its box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HAlign {
    Left,
    Center,
    Right,
}

struct TextMetricSlot {
    family_hash: u64,
    code_face: bool,
    bold: bool,
    px_bits: u32,
    scale_bits: u32,
    text: String,
    width: f64,
    height: f64,
    ink_offset: f64,
    row_width: f64,
}

struct TextElideSlot {
    family_hash: u64,
    code_face: bool,
    bold: bool,
    px_bits: u32,
    scale_bits: u32,
    max_w_q: u32,
    src: String,
    elided: String,
    width: f64,
    height: f64,
    ink_offset: f64,
}

struct FnvHasher(u64);

impl FnvHasher {
    #[inline]
    fn new() -> Self {
        Self(0xcbf29ce484222325)
    }
    #[inline]
    fn write_bytes(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 ^= b as u64;
            self.0 = self.0.wrapping_mul(0x100000001b3);
        }
    }
    #[inline]
    fn write_u64(&mut self, v: u64) {
        self.write_bytes(&v.to_ne_bytes());
    }
    #[inline]
    fn write_u32(&mut self, v: u32) {
        self.write_bytes(&v.to_ne_bytes());
    }
    #[inline]
    fn write_u8(&mut self, v: u8) {
        self.write_bytes(&[v]);
    }
}

#[inline]
fn font_family_hash(face: &DrawText) -> u64 {
    let mut h = FnvHasher::new();
    for id in face.text_style.font_family.member_ids() {
        h.write_bytes(id.as_bytes());
        h.write_u8(0xff);
    }
    h.0
}

#[inline]
fn hash_metric_key(
    family_hash: u64,
    code_face: bool,
    bold: bool,
    px_bits: u32,
    scale_bits: u32,
    s: &str,
) -> usize {
    let mut h = FnvHasher::new();
    h.write_u64(family_hash);
    h.write_u8(((code_face as u8) << 1) | (bold as u8));
    h.write_u32(px_bits);
    h.write_u32(scale_bits);
    h.write_bytes(s.as_bytes());
    (h.0 as usize) & 511
}

#[inline]
fn hash_elide_key(
    family_hash: u64,
    code_face: bool,
    bold: bool,
    px_bits: u32,
    scale_bits: u32,
    max_w_q: u32,
    s: &str,
) -> usize {
    let mut h = FnvHasher::new();
    h.write_u64(family_hash);
    h.write_u8(((code_face as u8) << 1) | (bold as u8));
    h.write_u32(px_bits);
    h.write_u32(scale_bits);
    h.write_u32(max_w_q);
    h.write_bytes(s.as_bytes());
    (h.0 as usize) & 255
}

/// The kit — see the module note. One of these per surface widget.
#[derive(Script, ScriptHook)]
pub struct ShellDraw {
    #[live]
    pub fill: DrawShellFill,
    #[live]
    pub chrome: DrawShellChrome,
    #[live]
    pub ring: DrawShellRing,
    #[live]
    pub glass: DrawShellGlass,
    #[live]
    pub text: DrawText,
    #[live]
    pub text_bold: DrawText,
    /// The theme's code face ([`Self::with_code`]).
    #[live]
    pub text_code: DrawText,
    #[rust]
    code_face: bool,
    #[live]
    pub icons: ShellIcons,
    /// The material every surface drawn through this kit paints with —
    /// `set_material`; the flat one until `App::apply_material_to_chrome`
    /// (main.rs) hands over another.
    /// The platform's text size preference (Android's font scale), applied
    /// to every label drawn through this kit; 0 until set, meaning 1.
    #[rust]
    text_scale: f64,
    #[rust]
    material: MaterialTokens,
    #[rust]
    palette: Option<super::ShellPalette>,
    /// The overlay draw list a glass surface is hoisted into — created on
    /// the first glass draw, reused on every one after.
    #[rust]
    overlay: Option<DrawList2d>,
    /// Between `begin_surface` and `end_surface`: the surface was hoisted
    /// into `overlay`.
    #[rust]
    hoisted: bool,
    /// Between `begin_surface` and `end_surface`: what's drawn lies over the
    /// windows, and their web views leave room for it (`covers`).
    #[rust]
    in_surface: bool,
    /// The frame `overlay` was last begun in — a surface hoists once per
    /// frame (see `begin_surface`).
    #[rust]
    hoist_redraw_id: u64,
    /// The double-hoist warning fires once per kit.
    #[rust]
    hoist_warned: bool,
    /// A refused second hoist (see `begin_surface`) has this one surface
    /// drawing flat. A flag rather than a write to `material`: the material
    /// stays what `set_material` said, and the flag heals itself at the
    /// next `begin_surface` even when the caller skipped `end_surface`.
    #[rust]
    force_flat: bool,
    /// Fixed-size direct-mapped caches for single-line text metrics & elision so
    /// 120Hz scrolling avoids repeated binary-search shaping and String allocations.
    #[rust]
    metric_cache: Vec<Option<TextMetricSlot>>,
    #[rust]
    elide_cache: Vec<Option<TextElideSlot>>,
}

/// Makepad sizes text in POINTS; the QML scale is in pixels.
pub fn px_to_pt(px: f64) -> f32 {
    (px * 0.75) as f32
}

pub fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect {
        pos: dvec2(x, y),
        size: dvec2(w.max(0.0), h.max(0.0)),
    }
}

/// Shrink a rect on every side (QML `anchors.margins`).
pub fn inset(r: Rect, by: f64) -> Rect {
    rect(
        r.pos.x + by,
        r.pos.y + by,
        (r.size.x - by * 2.0).max(0.0),
        (r.size.y - by * 2.0).max(0.0),
    )
}

pub fn contains(r: Rect, p: Vec2d) -> bool {
    p.x >= r.pos.x && p.x < r.pos.x + r.size.x && p.y >= r.pos.y && p.y < r.pos.y + r.size.y
}

/// Cut `h` off the top of `r`, returning (the strip, the rest).
pub fn cut_top(r: Rect, h: f64) -> (Rect, Rect) {
    let h = h.min(r.size.y);
    (
        rect(r.pos.x, r.pos.y, r.size.x, h),
        rect(r.pos.x, r.pos.y + h, r.size.x, r.size.y - h),
    )
}

impl ShellDraw {
    // ------------------------------------------------------------- text

    fn face(&mut self, bold: bool) -> &mut DrawText {
        if self.code_face {
            &mut self.text_code
        } else if bold {
            &mut self.text_bold
        } else {
            &mut self.text
        }
    }

    fn metric_for(
        &mut self,
        cx: &mut Cx2d,
        bold: bool,
        px: f64,
        s: &str,
    ) -> (f64, f64, f64, f64, bool) {
        let code_face = self.code_face;
        let pt = px_to_pt(px);
        let px_bits = pt.to_bits();
        let (family_hash, scale_bits) = {
            let face = if code_face {
                &self.text_code
            } else if bold {
                &self.text_bold
            } else {
                &self.text
            };
            (font_family_hash(face), face.font_scale.to_bits())
        };
        let slot_idx = hash_metric_key(family_hash, code_face, bold, px_bits, scale_bits, s);
        if let Some(Some(slot)) = self.metric_cache.get(slot_idx) {
            if slot.family_hash == family_hash
                && slot.code_face == code_face
                && slot.bold == bold
                && slot.px_bits == px_bits
                && slot.scale_bits == scale_bits
                && slot.text == s
            {
                return (slot.width, slot.height, slot.ink_offset, slot.row_width, true);
            }
        }
        let face = self.face(bold);
        face.text_style.font_size = pt;
        let run = face.layout(cx, 0.0, 0.0, None, false, Align::default(), s);
        let font_scale = face.font_scale;
        let width = run.size_in_lpxs.width as f64;
        let height = run.size_in_lpxs.height as f64;
        let ink_offset = run.ink_center_offset_in_lpxs() as f64;
        let row_width = run
            .rows
            .first()
            .map(|row| (row.width_in_lpxs * font_scale) as f64)
            .unwrap_or(0.0);
        let complete = run
            .rows
            .iter()
            .flat_map(|row| &row.glyphs)
            .all(|g| g.id != 0);
        if complete {
            if self.metric_cache.len() < 512 {
                self.metric_cache.resize_with(512, || None);
            }
            self.metric_cache[slot_idx] = Some(TextMetricSlot {
                family_hash,
                code_face,
                bold,
                px_bits,
                scale_bits,
                text: s.to_string(),
                width,
                height,
                ink_offset,
                row_width,
            });
        }
        (width, height, ink_offset, row_width, complete)
    }

    /// Measure and draw in the theme's code face while `f` runs (code
    /// blocks, inline code); every other label uses the theme's regular and
    /// bold faces.
    pub fn with_code<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        let was = std::mem::replace(&mut self.code_face, true);
        let out = f(self);
        self.code_face = was;
        out
    }

    /// Width of one line at a px size — QML's `Text.implicitWidth`.
    pub fn measure(&mut self, cx: &mut Cx2d, bold: bool, px: f64, s: &str) -> f64 {
        if s.is_empty() {
            return 0.0;
        }
        self.metric_for(cx, bold, px, s).3
    }

    /// `elide: Text.ElideRight`.
    pub fn elide(&mut self, cx: &mut Cx2d, bold: bool, px: f64, s: &str, max_w: f64) -> String {
        if max_w <= 0.0 || s.is_empty() {
            return String::new();
        }
        let code_face = self.code_face;
        let pt = px_to_pt(px);
        let px_bits = pt.to_bits();
        let max_w_q = (max_w.max(0.0) * 2.0).round() as u32;
        let (family_hash, scale_bits) = {
            let face = if code_face {
                &self.text_code
            } else if bold {
                &self.text_bold
            } else {
                &self.text
            };
            (font_family_hash(face), face.font_scale.to_bits())
        };
        let slot_idx = hash_elide_key(family_hash, code_face, bold, px_bits, scale_bits, max_w_q, s);
        if let Some(Some(slot)) = self.elide_cache.get(slot_idx) {
            if slot.family_hash == family_hash
                && slot.code_face == code_face
                && slot.bold == bold
                && slot.px_bits == px_bits
                && slot.scale_bits == scale_bits
                && slot.max_w_q == max_w_q
                && slot.src == s
            {
                return slot.elided.clone();
            }
        }
        let (w, h, ink, row_w, complete) = self.metric_for(cx, bold, px, s);
        let (elided, ew, eh, eink, ecomplete) = if row_w <= max_w {
            (s.to_string(), w, h, ink, complete)
        } else {
            let chars: Vec<char> = s.chars().collect();
            let mut lo = 0usize;
            let mut hi = chars.len();
            let mut candidate = String::with_capacity(s.len() + 3);
            while lo < hi {
                let mid = (lo + hi + 1) / 2;
                candidate.clear();
                for &ch in &chars[..mid] {
                    candidate.push(ch);
                }
                candidate.push('\u{2026}');
                if self.measure(cx, bold, px, &candidate) <= max_w {
                    lo = mid;
                } else {
                    hi = mid - 1;
                }
                if lo == hi {
                    break;
                }
            }
            candidate.clear();
            for &ch in &chars[..lo] {
                candidate.push(ch);
            }
            candidate.push('\u{2026}');
            let (ew, eh, eink, _, ec) = self.metric_for(cx, bold, px, &candidate);
            (candidate, ew, eh, eink, complete && ec)
        };
        if ecomplete {
            if self.elide_cache.len() < 256 {
                self.elide_cache.resize_with(256, || None);
            }
            self.elide_cache[slot_idx] = Some(TextElideSlot {
                family_hash,
                code_face,
                bold,
                px_bits,
                scale_bits,
                max_w_q,
                src: s.to_string(),
                elided: elided.clone(),
                width: ew,
                height: eh,
                ink_offset: eink,
            });
        }
        elided
    }

    /// `wrapMode: WordWrap` with `elide: ElideRight` on the last line and a
    /// `maximumLineCount` cap — the notification card's summary (2) and
    /// body (3).
    pub fn wrap(
        &mut self,
        cx: &mut Cx2d,
        bold: bool,
        px: f64,
        text: &str,
        max_w: f64,
        max_lines: usize,
    ) -> Vec<String> {
        let mut lines = self.wrap_lines(cx, bold, px, text, max_w, false);
        // Anything that did not fit is elided onto the last line.
        if lines.len() > max_lines {
            lines.truncate(max_lines);
            if let Some(last) = lines.last_mut() {
                last.push('\u{2026}');
            }
        }
        if lines.is_empty() && !text.is_empty() {
            lines.push(self.elide(cx, bold, px, text, max_w));
        }
        lines
    }

    /// Text being typed, wrapped to `max_w` with every character kept
    /// ([`wrap_exact`]).
    pub fn wrap_input(&mut self, cx: &mut Cx2d, px: f64, text: &str, max_w: f64) -> Vec<String> {
        wrap_exact(text, max_w, |s| self.measure(cx, false, px, s))
    }

    /// Every line of `text` wrapped to `max_w` ([`wrap_with`]), blank lines
    /// kept when `keep_blank` says.
    pub fn wrap_lines(&mut self, cx: &mut Cx2d, bold: bool, px: f64, text: &str, max_w: f64, keep_blank: bool) -> Vec<String> {
        wrap_with(text, max_w, keep_blank, |s| self.measure(cx, bold, px, s))
    }

    /// One line, placed at an absolute top-left.
    pub fn text_at(
        &mut self,
        cx: &mut Cx2d,
        pos: Vec2d,
        bold: bool,
        px: f64,
        color: Vec4f,
        s: &str,
    ) {
        if s.is_empty() {
            return;
        }
        let face = self.face(bold);
        face.text_style.font_size = px_to_pt(px);
        face.color = color;
        face.draw_abs(cx, pos, s);
    }

    /// One line inside a box: horizontally per `align`, vertically centered
    /// on the ink — what every QML label in the kit does.
    /// The person's text size preference: labels grow with it, within the
    /// room the shell's fixed layout has (a quarter more at most).
    pub fn set_text_scale(&mut self, scale: f64) {
        self.text_scale = if scale > 0.0 { scale.clamp(0.85, 1.25) } else { 0.0 };
    }
    pub(crate) fn text_scale(&self) -> f64 {
        if self.text_scale > 0.0 { self.text_scale } else { 1.0 }
    }
    pub fn label(
        &mut self,
        cx: &mut Cx2d,
        r: Rect,
        bold: bool,
        px: f64,
        color: Vec4f,
        align: HAlign,
        s: &str,
    ) {
        if s.is_empty() {
            return;
        }
        let px = px * self.text_scale();
        let (w, h, ink_offset, _, _) = self.metric_for(cx, bold, px, s);
        let x = match align {
            HAlign::Left => r.pos.x,
            HAlign::Center => r.pos.x + (r.size.x - w) * 0.5,
            HAlign::Right => r.pos.x + r.size.x - w,
        };
        let y = r.pos.y + (r.size.y - h) * 0.5 + ink_offset;
        let dpi = cx.current_dpi_factor();
        let origin = dvec2((x * dpi).round() / dpi, (y * dpi).round() / dpi);
        self.text_at(cx, origin, bold, px, color, s);
    }
    fn label_px(
        &mut self,
        cx: &mut Cx2d,
        r: Rect,
        bold: bool,
        px: f64,
        color: Vec4f,
        align: HAlign,
        s: &str,
    ) -> Option<Trace> {
        if s.is_empty() {
            return None;
        }
        let face = self.face(bold);
        face.text_style.font_size = px_to_pt(px);
        let run = face.layout(cx, 0.0, 0.0, None, false, Align::default(), s);
        let font_scale = face.font_scale;
        let w = run.size_in_lpxs.width as f64;
        let x = match align {
            HAlign::Left => r.pos.x,
            HAlign::Center => r.pos.x + (r.size.x - w) * 0.5,
            HAlign::Right => r.pos.x + r.size.x - w,
        };
        let y = r.pos.y + (r.size.y - run.size_in_lpxs.height as f64) * 0.5 + run.ink_center_offset_in_lpxs() as f64;
        let dpi = cx.current_dpi_factor();
        let origin = dvec2((x*dpi).round()/dpi, (y*dpi).round()/dpi);
        self.text_at(cx, origin, bold, px, color, s);
        Some(Trace { laidout: run, origin, font_scale })
    }

    /// As `label`, elided to the box first (zero-allocation direct-mapped cache hit path).
    pub fn label_elided(
        &mut self,
        cx: &mut Cx2d,
        r: Rect,
        bold: bool,
        px: f64,
        color: Vec4f,
        align: HAlign,
        s: &str,
    ) {
        if s.is_empty() || r.size.x <= 0.0 {
            return;
        }
        let px = px * self.text_scale();
        let code_face = self.code_face;
        let pt = px_to_pt(px);
        let px_bits = pt.to_bits();
        let max_w_q = (r.size.x.max(0.0) * 2.0).round() as u32;
        let (family_hash, scale_bits) = {
            let face = if code_face {
                &self.text_code
            } else if bold {
                &self.text_bold
            } else {
                &self.text
            };
            (font_family_hash(face), face.font_scale.to_bits())
        };
        let slot_idx = hash_elide_key(family_hash, code_face, bold, px_bits, scale_bits, max_w_q, s);
        if let Some(Some(slot)) = self.elide_cache.get(slot_idx) {
            if slot.family_hash == family_hash
                && slot.code_face == code_face
                && slot.bold == bold
                && slot.px_bits == px_bits
                && slot.scale_bits == scale_bits
                && slot.max_w_q == max_w_q
                && slot.src == s
            {
                let x = match align {
                    HAlign::Left => r.pos.x,
                    HAlign::Center => r.pos.x + (r.size.x - slot.width) * 0.5,
                    HAlign::Right => r.pos.x + r.size.x - slot.width,
                };
                let y = r.pos.y + (r.size.y - slot.height) * 0.5 + slot.ink_offset;
                let dpi = cx.current_dpi_factor();
                let origin = dvec2((x * dpi).round() / dpi, (y * dpi).round() / dpi);
                let face = if code_face {
                    &mut self.text_code
                } else if bold {
                    &mut self.text_bold
                } else {
                    &mut self.text
                };
                face.text_style.font_size = pt;
                face.color = color;
                face.draw_abs(cx, origin, &slot.elided);
                return;
            }
        }
        let elided = self.elide(cx, bold, px, s, r.size.x);
        if elided.is_empty() {
            return;
        }
        let (w, h, ink_offset, _, _) = self.metric_for(cx, bold, px, &elided);
        let x = match align {
            HAlign::Left => r.pos.x,
            HAlign::Center => r.pos.x + (r.size.x - w) * 0.5,
            HAlign::Right => r.pos.x + r.size.x - w,
        };
        let y = r.pos.y + (r.size.y - h) * 0.5 + ink_offset;
        let dpi = cx.current_dpi_factor();
        let origin = dvec2((x * dpi).round() / dpi, (y * dpi).round() / dpi);
        self.text_at(cx, origin, bold, px, color, &elided);
    }

    /// As `label_elided`, telling where the text went ([`Trace`]).
    #[allow(clippy::too_many_arguments)]
    pub fn label_traced(
        &mut self,
        cx: &mut Cx2d,
        r: Rect,
        bold: bool,
        px: f64,
        color: Vec4f,
        align: HAlign,
        s: &str,
    ) -> Option<Trace> {
        let px = px * self.text_scale();
        let s = self.elide(cx, bold, px, s, r.size.x);
        self.label_px(cx, r, bold, px, color, align, &s)
    }

    // ---------------------------------------------------------- material

    /// Hand the kit the material its surfaces paint with. Nothing redraws
    /// here; the next `begin_surface` and `card` read it.
    pub fn set_material(&mut self, m: MaterialTokens) {
        self.material = m;
    }

    pub fn set_palette(&mut self, palette: Option<super::ShellPalette>) {
        self.palette = palette;
    }

    pub fn tokens(&self, base: ShellTokens) -> ShellTokens {
        base.with_palette(self.palette)
    }

    /// What `begin_surface` and `card` paint with right now — the flat
    /// material until `set_material` says otherwise, and reported flat for
    /// the rest of a surface whose hoist was refused, so a caller branching
    /// on `is_glass()` agrees with what the kit will draw.
    pub fn material(&self) -> MaterialTokens {
        if self.force_flat {
            MaterialTokens {
                glass: 0.0,
                ..self.material
            }
        } else {
            self.material
        }
    }

    /// Whether the glass paths draw right now: a glass material, and no
    /// refused hoist in progress.
    fn paints_glass(&self) -> bool {
        self.material.is_glass() && !self.force_flat
    }

    // ---------------------------------------------------------- surfaces

    /// Start drawing one surface. Under glass this hoists everything drawn
    /// until `end_surface` into the kit's own overlay draw list — the
    /// pyramid snapshot is only handed out while an overlay is drawing,
    /// and overlays stay out of the capture, so glass never refracts
    /// itself — and binds the snapshot to the glass shader. Under flat it
    /// returns at once. Overlay lists composite in DRAW order — each
    /// `begin_overlay_reuse` stamps this frame's order — so the call must
    /// happen every frame, open or closed, to keep the surface in tree
    /// order. A surface may be hoisted once per frame: a second hoist
    /// would clear the same list under entries the ancestor still aligns.
    pub fn begin_surface(&mut self, cx: &mut Cx2d) {
        // Both reset here, not only in `end_surface`, so a surface that
        // returned early last frame does not stay hoisted or flat for good.
        self.hoisted = false;
        self.force_flat = false;
        self.in_surface = true;
        makepad_widgets::web_reader::begin_web_view_surface();
        if !self.material.is_glass() {
            return;
        }
        if !cx.is_drawing_overlay() {
            let redraw_id = cx.redraw_id();
            if self.hoist_redraw_id == redraw_id {
                if !self.hoist_warned {
                    log!("ShellDraw: surface hoisted twice in one frame; the second hoist is skipped and that draw is flat");
                    self.hoist_warned = true;
                }
                // The un-hoisted body draws flat, by flag: the material is
                // the kit's own state and only `set_material` writes it.
                self.force_flat = true;
                return;
            }
            self.hoist_redraw_id = redraw_id;
            if self.overlay.is_none() {
                self.overlay = Some(DrawList2d::new(cx));
            }
            self.overlay.as_mut().unwrap().begin_overlay_reuse(cx);
            self.hoisted = true;
        }
        let snapshot = request_window_gauss(cx);
        self.bind_snapshot(cx, snapshot);
    }

    /// Close what `begin_surface` opened: ends the kit's overlay list when
    /// this draw was hoisted and lifts a refused hoist's flat flag; a no-op
    /// under flat.
    pub fn end_surface(&mut self, cx: &mut Cx2d) {
        self.in_surface = false;
        makepad_widgets::web_reader::end_web_view_surface();
        if self.hoisted {
            if let Some(list) = self.overlay.as_mut() {
                list.end(cx);
            }
            self.hoisted = false;
        }
        self.force_flat = false;
    }

    /// The pyramid textures and the material-wide uniforms onto the glass
    /// shader (mirrors `GaussRoundedView::bind_snapshot`). `begin_surface`
    /// binds the window's own capture; a compositor with a snapshot of its
    /// own hands it in here instead.
    pub fn bind_snapshot(&mut self, cx: &mut Cx2d, snapshot: Option<GaussBlurSnapshot>) {
        let m = self.material;
        let draw = &mut self.glass.draw_vars;
        match snapshot {
            Some(s) => {
                draw.set_texture(0, &s.scene_texture);
                for slot in 1..=GAUSS_VIEW_LEVELS {
                    match s.mip_textures.get(slot - 1) {
                        Some(t) => draw.set_texture(slot, t),
                        None => draw.empty_texture(slot),
                    }
                }
                draw.set_uniform(
                    cx,
                    live_id!(source_size),
                    &[s.source_size.x as f32, s.source_size.y as f32],
                );
                draw.set_uniform(cx, live_id!(source_y_flip), &[s.source_y_flip]);
                draw.set_uniform(cx, live_id!(has_gauss), &[1.0]);
            }
            None => {
                for slot in 0..=GAUSS_VIEW_LEVELS {
                    draw.empty_texture(slot);
                }
                draw.set_uniform(cx, live_id!(source_size), &[1.0, 1.0]);
                draw.set_uniform(cx, live_id!(source_y_flip), &[0.0]);
                draw.set_uniform(cx, live_id!(has_gauss), &[0.0]);
            }
        }
        draw.set_uniform(cx, live_id!(blur_level), &[m.blur_level as f32]);
        draw.set_uniform(cx, live_id!(lensing_effect), &[m.lensing_effect as f32]);
        draw.set_uniform(cx, live_id!(lensing_strength), &[m.lensing_strength as f32]);
        draw.set_uniform(cx, live_id!(lensing_width), &[m.lensing_width as f32]);
        draw.set_uniform(
            cx,
            live_id!(diffraction_strength),
            &[m.diffraction_strength as f32],
        );
    }

    /// One glass quad: the material at `radius` (visual px), with or
    /// without its drop shadow. Draws nothing unless the kit paints glass
    /// right now — flat callers paint their own fill, and after a refused
    /// hoist `begin_surface` returned before `bind_snapshot`, so a quad
    /// here would sample stale or empty textures in the body pass.
    pub fn glass_rect(&mut self, cx: &mut Cx2d, r: Rect, radius: f64, shadow: bool) {
        self.glass_quad(cx, r, radius, shadow, self.material.border_alpha, 1.0);
    }

    /// A window's glass frame: the material without its shadow (the desk
    /// casts the window's), the ring at `border_alpha` — the desk dims it on
    /// an unfocused window — and the whole quad at `opacity`, the chrome's
    /// popin and style-tween fade. Same guard as `glass_rect`.
    pub fn glass_frame(&mut self, cx: &mut Cx2d, r: Rect, radius: f64, border_alpha: f32, opacity: f32) {
        self.glass_quad(cx, r, radius, false, border_alpha, opacity);
    }

    /// A free-floating glass surface — the shelf's pill: `glass_rect` with
    /// the material's shadow, the whole quad at `opacity` so a style tween
    /// fades shadow, fill and ring as one. Same guard as `glass_rect`.
    pub fn glass_pill(&mut self, cx: &mut Cx2d, r: Rect, radius: f64, opacity: f32) {
        self.glass_quad(cx, r, radius, true, self.material.border_alpha, opacity);
    }

    /// A surface's ground lies over the windows. A native web view would lie over it,
    /// unless it leaves room: every surface says so by drawing through the kit.
    fn covers(&self, r: Rect, radius: f64) {
        if self.in_surface {
            makepad_widgets::web_reader::cover_web_views(r, radius);
        }
    }

    fn glass_quad(&mut self, cx: &mut Cx2d, r: Rect, radius: f64, shadow: bool, border_alpha: f32, opacity: f32) {
        if !self.paints_glass() || r.size.x <= 0.0 || r.size.y <= 0.0 || opacity <= 0.0 {
            return;
        }
        self.covers(r, radius);
        let m = self.material;
        let g = &mut self.glass;
        g.tint_color = alpha(m.tint_color, m.tint_alpha);
        g.border_color = alpha(m.border_color, border_alpha);
        g.border_width = m.border_width as f32;
        g.corner_radius = (radius * 0.5) as f32;
        g.shadow_color = alpha(m.shadow_color, if shadow { m.shadow_alpha } else { 0.0 });
        g.shadow_radius = if shadow { m.shadow_radius as f32 } else { 0.0 };
        g.shadow_offset_y = if shadow { m.shadow_offset_y as f32 } else { 0.0 };
        g.fallback_color = m.fallback_color;
        g.specular_strength = m.specular_strength;
        g.noise_strength = m.noise_strength;
        g.opacity = opacity.min(1.0);
        g.draw_abs(cx, r);
    }

    /// The bar's strip under glass: the material, near-square (the shader
    /// floors the half-radius at 1px), no shadow. Nothing under flat — the
    /// flat bar paints its own fill (`glass_rect` holds the guard).
    pub fn glass_strip(&mut self, cx: &mut Cx2d, r: Rect) {
        self.glass_rect(cx, r, 0.0, false);
    }

    /// `glass_strip` without its ring: a Mac's menu bar ends in nothing.
    pub fn glass_strip_plain(&mut self, cx: &mut Cx2d, r: Rect) {
        self.glass_quad(cx, r, 0.0, false, 0.0, 1.0);
    }

    /// A rounded ring `width` px wide just inside `r`, with `radius` px
    /// corners: the keyboard's focus ring.
    pub fn focus_ring(&mut self, cx: &mut Cx2d, r: Rect, radius: f64, width: f64, color: Vec4f) {
        if color.w <= 0.0 || r.size.x <= 0.0 || r.size.y <= 0.0 {
            return;
        }
        if width <= 0.0 {
            self.covers(r, radius);
        }
        self.ring.color = color;
        self.ring.radius = radius as f32;
        self.ring.width = width as f32;
        self.ring.draw_abs(cx, r);
    }

    /// A filled rounded rectangle: a menu bar item's wash.
    /// A Mac panel's lights, the first disc at `x`, `y`, 12 points across and
    /// 20 apart. Only close works; the other two are the gray of a control with
    /// nothing to do, as on a Mac's own panels. A panel not in front has all
    /// three gray until the pointer is on them. Answers where close is.
    pub fn mac_panel_lights(&mut self, cx: &mut Cx2d, x: f64, y: f64, lights: PanelLights) -> Rect {
        let idle = if lights.dark { super::rgb(82, 82, 86) } else { super::rgb(208, 208, 212) };
        let close = rect(x, y, 12.0, 12.0);
        let color = if !lights.front && !lights.over {
            idle
        } else if lights.down {
            super::darker(super::rgb(255, 95, 86), 1.14)
        } else {
            super::rgb(255, 95, 86)
        };
        self.rounded(cx, close, 3.0, color);
        self.rounded(cx, rect(x + 20.0, y, 12.0, 12.0), 3.0, idle);
        self.rounded(cx, rect(x + 40.0, y, 12.0, 12.0), 3.0, idle);
        if lights.over {
            self.icon_centered(cx, Ico::Close, close, 9.0, super::rgb(120, 25, 20));
        }
        close
    }

    pub fn rounded(&mut self, cx: &mut Cx2d, r: Rect, radius: f64, color: Vec4f) {
        self.focus_ring(cx, r, radius, 0.0, color);
    }

    /// A flat fill.
    pub fn solid(&mut self, cx: &mut Cx2d, r: Rect, color: Vec4f) {
        if color.w <= 0.0 || r.size.x <= 0.0 || r.size.y <= 0.0 {
            return;
        }
        self.covers(r, 0.0);
        self.fill.color = color;
        self.fill.draw_abs(cx, r);
    }

    /// `BorderSurface`: fill + ring. `border_end`/`angle` let a theme's
    /// hyprland gradient through.
    pub fn bordered(
        &mut self,
        cx: &mut Cx2d,
        r: Rect,
        fill: Vec4f,
        border: Vec4f,
        border_end: Vec4f,
        angle: f32,
        width: f64,
    ) {
        if r.size.x <= 0.0 || r.size.y <= 0.0 {
            return;
        }
        if fill.w > 0.0 {
            self.covers(r, 0.0);
        }
        // Under glass (the Mac family) a control is rounded: fill, then its ring.
        if self.paints_glass() && r.size.y <= 44.0 {
            self.rounded(cx, r, 3.0, fill);
            if width > 0.0 && border.w > 0.0 {
                self.focus_ring(cx, r, 3.0, width, border);
            }
            return;
        }
        self.chrome.color = fill;
        self.chrome.border_color = if width > 0.0 {
            border
        } else {
            alpha(border, 0.0)
        };
        self.chrome.border_color_end = if width > 0.0 {
            border_end
        } else {
            alpha(border_end, 0.0)
        };
        self.chrome.border_angle = angle;
        self.chrome.border_width = width as f32;
        self.chrome.draw_abs(cx, r);
    }

    /// A themed card: `[popups]` / `[menu]` / `[notifications]` chrome.
    /// Flat: the token fill and ring. Glass: the material, refracting what
    /// lies beneath — the token's own colours are the flat look's, and the
    /// radius is the material's (the shader takes it per draw, so the card
    /// hands it over rather than the token).
    pub fn card(&mut self, cx: &mut Cx2d, r: Rect, s: &SurfaceTokens) {
        self.card_faded(cx, r, s, 1.0);
    }

    /// [`Self::card`] with corners of at most `radius`.
    pub fn card_no_rounder(&mut self, cx: &mut Cx2d, r: Rect, s: &SurfaceTokens, radius: f64) {
        let round = self.material.corner_radius;
        self.material.corner_radius = round.min(radius);
        self.card(cx, r, s);
        self.material.corner_radius = round;
    }

    /// [`Self::card`] at `opacity`, fill, ring and shadow as one (a toast
    /// fades as it slides in and out).
    pub fn card_faded(&mut self, cx: &mut Cx2d, r: Rect, s: &SurfaceTokens, opacity: f32) {
        if self.paints_glass() {
            self.glass_pill(cx, r, self.material.corner_radius, opacity);
            return;
        }
        self.bordered(
            cx,
            r,
            fade(s.bg(), opacity),
            fade(s.border_start(), opacity),
            fade(s.border_stop(), opacity),
            s.border_angle,
            s.border_width,
        );
    }

    /// A control face in one of the shared states (`Style.controlFill` +
    /// `Border.controlSpec`).
    pub fn control(&mut self, cx: &mut Cx2d, r: Rect, c: &ControlTokens, state: CtrlState) {
        let border = c.border(state);
        self.bordered(
            cx,
            r,
            c.fill(state),
            border,
            border,
            0.0,
            c.border_width(state),
        );
    }

    /// `CursorSurface`: nothing at rest, the hover fill under the cursor,
    /// the selected fill for the current row.
    pub fn cursor_surface(
        &mut self,
        cx: &mut Cx2d,
        r: Rect,
        c: &ControlTokens,
        has_cursor: bool,
        current: bool,
    ) {
        let fill = c.cursor_fill(has_cursor, current);
        if fill.w > 0.0 {
            self.solid(cx, r, fill);
        }
    }

    /// `PanelSeparator` — a 1px rule at `foreground` × strength (0.12).
    pub fn separator(&mut self, cx: &mut Cx2d, r: Rect, foreground: Vec4f, strength: f32) {
        self.solid(
            cx,
            rect(r.pos.x, r.pos.y, r.size.x, 1.0),
            alpha(foreground, strength),
        );
    }

    // ------------------------------------------------------------- icons

    /// One SVG, fitted into `r` and tinted.
    pub fn icon(&mut self, cx: &mut Cx2d, ico: Ico, r: Rect, color: Vec4f) {
        if r.size.x <= 0.0 || r.size.y <= 0.0 || color.w <= 0.0 {
            return;
        }
        let svg = self.icons.get(ico);
        svg.color = color;
        svg.draw_abs(cx, r);
    }

    /// An icon centered in a slot at `size` px square (the bar's
    /// `iconCanvas` inside its `iconSlot`).
    pub fn icon_centered(&mut self, cx: &mut Cx2d, ico: Ico, slot: Rect, size: f64, color: Vec4f) {
        let r = rect(
            (slot.pos.x + (slot.size.x - size) * 0.5).floor(),
            (slot.pos.y + (slot.size.y - size) * 0.5).floor(),
            size,
            size,
        );
        self.icon(cx, ico, r, color);
    }

    // --------------------------------------------------------- controls

    /// `Ui/Button.qml`: `[icon] [label]` centered, `controlPaddingX/Y`
    /// padding, `controlGap` between them. Returns the rect it drew into.
    #[allow(clippy::too_many_arguments)]
    pub fn button(
        &mut self,
        cx: &mut Cx2d,
        r: Rect,
        tok: &ShellTokens,
        state: CtrlState,
        icon: Option<Ico>,
        text: &str,
        px: f64,
        foreground: Vec4f,
        bordered: bool,
    ) {
        let c = &tok.controls;
        if bordered || !matches!(state, CtrlState::Normal) {
            self.control(cx, r, c, state);
        } else if state == CtrlState::Selected {
            self.solid(cx, r, c.fill(CtrlState::Selected));
        }
        let fg = if state == CtrlState::Disabled {
            super::darker(foreground, 2.0)
        } else {
            foreground
        };
        let gap = tok.spacing.control_gap;
        let icon_w = if icon.is_some() { tok.font.icon } else { 0.0 };
        let text_w = self.measure(cx, state == CtrlState::Selected, px, text);
        let total = icon_w + if icon.is_some() && !text.is_empty() { gap } else { 0.0 } + text_w;
        let mut x = r.pos.x + (r.size.x - total) * 0.5;
        if let Some(ico) = icon {
            self.icon_centered(
                cx,
                ico,
                rect(x, r.pos.y, icon_w, r.size.y),
                icon_w,
                fg,
            );
            x += icon_w + if text.is_empty() { 0.0 } else { gap };
        }
        if !text.is_empty() {
            self.label(
                cx,
                rect(x, r.pos.y, text_w, r.size.y),
                state == CtrlState::Selected,
                px,
                fg,
                HAlign::Left,
                text,
            );
        }
    }

    /// The implicit width of a `Button` — label + `controlPaddingX * 2`.
    pub fn button_width(
        &mut self,
        cx: &mut Cx2d,
        tok: &ShellTokens,
        icon: bool,
        text: &str,
        px: f64,
    ) -> f64 {
        let text_w = self.measure(cx, false, px, text);
        let icon_w = if icon { tok.font.icon } else { 0.0 };
        let gap = if icon && !text.is_empty() {
            tok.spacing.control_gap
        } else {
            0.0
        };
        text_w + icon_w + gap + tok.spacing.control_padding_x * 2.0
    }

    /// `Ui/ToggleSwitch.qml`: a track `max(22, round(controlHeight*0.55))`
    /// high, `1.9x` as wide, with a `0.72x` knob inset by the remainder.
    pub fn toggle_switch(
        &mut self,
        cx: &mut Cx2d,
        at: Vec2d,
        tok: &ShellTokens,
        checked: bool,
        foreground: Vec4f,
    ) -> Rect {
        let c = &tok.controls;
        let track_h = (tok.spacing.control_height * 0.55).round().max(22.0);
        let track_w = (track_h * 1.9).round();
        let knob = (track_h * 0.72).round().max(6.0);
        let inset_px = ((track_h - knob) / 2.0).round().max(1.0);
        let track = rect(at.x, at.y, track_w, track_h);
        let state = if checked {
            CtrlState::Selected
        } else {
            CtrlState::Normal
        };
        self.control(cx, track, c, state);
        let knob_x = if checked {
            track.pos.x + track.size.x - knob - inset_px
        } else {
            track.pos.x + inset_px
        };
        let knob_color = if checked {
            c.selected_color
        } else {
            super::darker(foreground, 1.25)
        };
        self.solid(
            cx,
            rect(knob_x, track.pos.y + inset_px, knob, knob),
            knob_color,
        );
        track
    }

    /// `Ui/PanelSlider.qml`: a `max(4, round(controlHeight*0.11))` track
    /// with a `max(14, round(controlHeight*0.38))` knob ringed in the panel
    /// background — the one place the kit uses a flat ring instead of a
    /// state token.
    #[allow(clippy::too_many_arguments)]
    pub fn panel_slider(
        &mut self,
        cx: &mut Cx2d,
        r: Rect,
        tok: &ShellTokens,
        progress: f64,
        foreground: Vec4f,
        background: Vec4f,
        hot: bool,
    ) {
        let c = &tok.controls;
        let track_h = (tok.spacing.control_height * 0.11).round().max(4.0);
        let knob = (tok.spacing.control_height * 0.38).round().max(14.0);
        let track = rect(
            r.pos.x,
            r.pos.y + (r.size.y - track_h) * 0.5,
            r.size.x,
            track_h,
        );
        self.solid(cx, track, alpha(foreground, c.selected_fill_alpha));
        let p = progress.clamp(0.0, 1.0);
        self.solid(
            cx,
            rect(track.pos.x, track.pos.y, track.size.x * p, track.size.y),
            foreground,
        );
        let scale = if hot { 1.15 } else { 1.0 };
        let ks = (knob * scale).round();
        let kx = (track.pos.x + track.size.x * p - ks * 0.5)
            .clamp(track.pos.x, track.pos.x + track.size.x - ks);
        let ky = r.pos.y + (r.size.y - ks) * 0.5;
        self.bordered(
            cx,
            rect(kx, ky, ks, ks),
            foreground,
            background,
            background,
            0.0,
            2.0,
        );
    }

    /// `Ui/TextField.qml`: the control face plus the text (or the
    /// placeholder at `darker(fg, 1.6)`) inset by `controlPaddingX` /
    /// `inputPaddingY`, with a 1px caret when focused.
    #[allow(clippy::too_many_arguments)]
    pub fn text_field(
        &mut self,
        cx: &mut Cx2d,
        r: Rect,
        tok: &ShellTokens,
        text: &str,
        placeholder: &str,
        focused: bool,
        hot: bool,
        foreground: Vec4f,
    ) {
        self.text_field_caret(cx, r, tok, text, placeholder, focused, hot, foreground, focused && !text.is_empty());
    }

    /// [`Self::text_field`] with the caret (at the end of the text, at the
    /// start of an empty field) drawn only when `caret` says: a blinking
    /// caret is drawn every other half second.
    pub fn text_field_caret(
        &mut self,
        cx: &mut Cx2d,
        r: Rect,
        tok: &ShellTokens,
        text: &str,
        placeholder: &str,
        focused: bool,
        hot: bool,
        foreground: Vec4f,
        caret: bool,
    ) {
        let state = if focused {
            CtrlState::Focus
        } else if hot {
            CtrlState::Hover
        } else {
            CtrlState::Normal
        };
        self.control(cx, r, &tok.controls, state);
        let inner = rect(
            r.pos.x + tok.spacing.control_padding_x,
            r.pos.y,
            (r.size.x - tok.spacing.control_padding_x * 2.0).max(0.0),
            r.size.y,
        );
        let px = tok.font.body;
        if text.is_empty() {
            self.label_elided(
                cx,
                inner,
                false,
                px,
                super::darker(foreground, 1.6),
                HAlign::Left,
                placeholder,
            );
        } else {
            self.label_elided(cx, inner, false, px, foreground, HAlign::Left, text);
        }
        if caret {
            let w = if text.is_empty() { 0.0 } else { self.measure(cx, false, px, text).min(inner.size.x) };
            self.solid(
                cx,
                rect(
                    inner.pos.x + w + 1.0,
                    inner.pos.y + (inner.size.y - px * 1.1) * 0.5,
                    1.0,
                    px * 1.1,
                ),
                foreground,
            );
        }
    }

    /// A text field's frame alone (its owner draws the text, the caret and
    /// the selection): focused, hovered or at rest.
    pub fn field_frame(&mut self, cx: &mut Cx2d, r: Rect, tok: &ShellTokens, focused: bool, hot: bool) {
        let state = if focused {
            CtrlState::Focus
        } else if hot {
            CtrlState::Hover
        } else {
            CtrlState::Normal
        };
        self.control(cx, r, &tok.controls, state);
    }

    /// A text field of several lines: `lines` (wrapped already) from the
    /// top, `line_h` apart and centred as a block; the placeholder while
    /// there is no text; the caret after the last line when `caret` says.
    /// Gives back the caret's rect (the input method's anchor).
    pub fn text_area(
        &mut self,
        cx: &mut Cx2d,
        r: Rect,
        tok: &ShellTokens,
        lines: &[String],
        line_h: f64,
        placeholder: &str,
        focused: bool,
        hot: bool,
        foreground: Vec4f,
        caret: bool,
    ) -> Rect {
        let state = if focused {
            CtrlState::Focus
        } else if hot {
            CtrlState::Hover
        } else {
            CtrlState::Normal
        };
        self.control(cx, r, &tok.controls, state);
        let inner = rect(
            r.pos.x + tok.spacing.control_padding_x,
            r.pos.y,
            (r.size.x - tok.spacing.control_padding_x * 2.0).max(0.0),
            r.size.y,
        );
        let px = tok.font.body;
        let n = lines.len().max(1) as f64;
        let top = r.pos.y + (r.size.y - n * line_h) * 0.5;
        if lines.iter().all(|l| l.is_empty()) && lines.len() <= 1 {
            self.label_elided(cx, rect(inner.pos.x, top, inner.size.x, line_h), false, px, super::darker(foreground, 1.6), HAlign::Left, placeholder);
        } else {
            for (i, line) in lines.iter().enumerate() {
                // A line's trailing spaces hang past its end: not drawn, so
                // they never elide the line.
                self.label_elided(cx, rect(inner.pos.x, top + i as f64 * line_h, inner.size.x, line_h), false, px, foreground, HAlign::Left, line.trim_end());
            }
        }
        // The caret goes after everything typed, spaces too.
        let last = lines.last().map(String::as_str).unwrap_or("");
        let w = if last.is_empty() { 0.0 } else { self.measure(cx, false, px * self.text_scale(), last).min(inner.size.x) };
        let at = rect(inner.pos.x + w + 1.0, top + (n - 1.0) * line_h + (line_h - px * 1.1) * 0.5, 1.0, px * 1.1);
        if caret {
            self.solid(cx, at, foreground);
        }
        at
    }

    /// `Ui/PanelSectionHeader.qml`: bold caption in `darker(fg, 1.4)`.
    pub fn section_header(&mut self, cx: &mut Cx2d, r: Rect, tok: &ShellTokens, fg: Vec4f, s: &str) {
        self.label(
            cx,
            r,
            true,
            tok.font.caption,
            super::darker(fg, 1.4),
            HAlign::Left,
            s,
        );
    }

    /// `Ui/PanelHero.qml`: the icon, a bold `title` line and an uppercase
    /// `caption` meta line at `darker(fg, 1.4)`, with an optional trailing
    /// control kept clear on the right.
    #[allow(clippy::too_many_arguments)]
    pub fn panel_hero(
        &mut self,
        cx: &mut Cx2d,
        r: Rect,
        tok: &ShellTokens,
        fg: Vec4f,
        icon: Ico,
        title: &str,
        meta: &str,
        trailing_inset: f64,
    ) {
        let icon_size = tok.font.display;
        self.icon_centered(
            cx,
            icon,
            rect(r.pos.x, r.pos.y, icon_size, r.size.y),
            icon_size,
            fg,
        );
        let x = r.pos.x + icon_size + 14.0;
        let w = (r.size.x - (x - r.pos.x) - trailing_inset).max(0.0);
        let dim = super::darker(fg, 1.4);
        let title_h = tok.font.title * 1.4;
        let meta_h = tok.font.caption * 1.4;
        let total = title_h + 2.0 + meta_h;
        let top = r.pos.y + (r.size.y - total) * 0.5;
        self.label_elided(
            cx,
            rect(x, top, w, title_h),
            true,
            tok.font.title,
            fg,
            HAlign::Left,
            title,
        );
        self.label_elided(
            cx,
            rect(x, top + title_h + 2.0, w, meta_h),
            true,
            tok.font.caption,
            dim,
            HAlign::Left,
            &meta.to_uppercase(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn points_are_three_quarters_of_pixels() {
        // The QML scale is px; makepad's font_size is pt.
        assert_eq!(px_to_pt(12.0), 9.0);
        assert_eq!(px_to_pt(28.0), 21.0);
    }

    #[test]
    fn measuring_labels_preserves_advances_without_rasterizing_glyphs() {
        let mut cx = Cx::new(Box::new(|_, _| {}));
        let mut kit = cx.with_vm(|vm| {
            makepad_widgets::script_mod(vm);
            let theme = crate::theme::BUNDLED_TOKYO_NIGHT_SPLASH;
            eval_theme(vm, "wm_theme", theme);
            eval_theme(vm, "wm_theme_shell", &crate::theme::shell_splash_block(theme));
            script_mod(vm);
            ShellDraw::script_new_with_default(vm)
        });
        let pass = DrawPass::new(&mut cx);
        pass.set_size(&mut cx, dvec2(640.0, 480.0));
        let event = DrawEvent::default();
        let mut draw = CxDraw::new(&mut cx, &event);
        draw.begin_pass(&pass, Some(2.0));
        let mut cx = Cx2d::new(&mut draw);
        for scale in [1.0, 1.5] {
            kit.text.font_scale = scale;
            for text in ["Apps", "Mail…", "office café", "first\nsecond", ""] {
                cx.fonts.borrow().rasterizer().borrow_mut().color_atlas_mut().take_dirty_image();
                let width = kit.measure(&mut cx, false, 16.0, text);
                let dirty = cx.fonts.borrow().rasterizer().borrow().color_atlas().dirty_rect();
                assert_eq!(dirty.size.width * dirty.size.height, 0,
                    "width-only measurement must not write glyph pixels");
                let prepared = kit.text.prepare_single_line_run(&mut cx, text)
                    .map(|run| run.width_in_lpxs as f64).unwrap_or(0.0);
                assert!((width - prepared).abs() < 0.001, "{text}: {width} != {prepared}");
                if !text.is_empty() { assert!(width > 0.0); }
            }
        }
        drop(cx);
        draw.end_pass(&pass);
    }

    #[test]
    fn rect_helpers_never_invert() {
        let r = rect(10.0, 10.0, 20.0, 20.0);
        assert_eq!(inset(r, 30.0).size.x, 0.0);
        let (top, rest) = cut_top(r, 5.0);
        assert_eq!(top.size.y, 5.0);
        assert_eq!(rest.pos.y, 15.0);
        assert_eq!(rest.size.y, 15.0);
        assert!(contains(r, dvec2(10.0, 10.0)));
        assert!(!contains(r, dvec2(30.0, 10.0)));
    }

    /// Evaluate one theme block the way `App::script_mod` does: leading
    /// comment lines shift the parser's spans, and the final statement is
    /// the result expression, so the body starts at the first statement
    /// and ends in a benign `true`.
    fn eval_theme(vm: &mut ScriptVm, name: &str, code: &str) {
        let mut body = code
            .lines()
            .skip_while(|l| {
                let t = l.trim();
                t.is_empty() || t.starts_with("//")
            })
            .collect::<Vec<_>>()
            .join("\n");
        body.push_str("\ntrue\n");
        vm.eval(ScriptMod {
            cargo_manifest_path: env!("CARGO_MANIFEST_DIR").to_string(),
            module_path: name.to_string(),
            file: "theme.splash".to_string(),
            line: 0,
            column: 0,
            code: body,
            values: vec![],
        });
    }

    /// A syntax-and-mapping guard: the kit's DSL evaluates without error,
    /// its literals land on the glass struct, and a kit nobody handed a
    /// material reports flat until `set_material`. Not a shader guard —
    /// an error in a shader body only surfaces in a draw.
    #[test]
    fn the_kit_defaults_to_the_flat_material() {
        let mut cx = Cx::new(Box::new(|_, _| {}));
        let (mut d, errors) = cx.with_vm(|vm| {
            makepad_widgets::script_mod(vm);
            // The kit's token defaults read `mod.wm_theme.shell.*`, so the
            // bundled theme goes in first, as at startup. Script errors are
            // captured: a kit whose defaults failed to evaluate is not the
            // kit this test is about.
            vm.bx.captured_errors = Some(Vec::new());
            let theme = crate::theme::BUNDLED_TOKYO_NIGHT_SPLASH;
            eval_theme(vm, "wm_theme", theme);
            eval_theme(
                vm,
                "wm_theme_shell",
                &crate::theme::shell_splash_block(theme),
            );
            script_mod(vm);
            let d = ShellDraw::script_new_with_default(vm);
            (d, vm.take_errors())
        });
        assert!(
            errors.is_empty(),
            "kit defaults did not evaluate: {errors:?}"
        );
        // Two literals from the DSL type default, on the struct.
        assert_eq!(d.glass.corner_radius, 6.0);
        assert_eq!(d.glass.border_width, 1.0);
        // The flat omarchy look every existing style gets.
        assert!(!d.material().is_glass());
        d.set_material(MaterialTokens {
            glass: 1.0,
            ..Default::default()
        });
        // No draw here, so no hoist was ever refused: the material is
        // reported as set, not forced flat.
        assert!(d.material().is_glass());
    }
}

/// Whether a line may break before and after `c` with no space between: the
/// CJK scripts (ideographs, kana, hangul) and their punctuation and
/// full-width forms.
pub fn breaks_anywhere(c: char) -> bool {
    matches!(c as u32,
        0x1100..=0x11FF | 0x2E80..=0x2FDF | 0x2FF0..=0x30FF | 0x3100..=0x33FF
        | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xA000..=0xA4CF | 0xAC00..=0xD7AF
        | 0xF900..=0xFAFF | 0xFE30..=0xFE4F | 0xFF00..=0xFFEF | 0x20000..=0x3FFFF)
}

/// Punctuation a line must not start with: it stays at the end of the line
/// before, a little past the edge (CJK line breaking's "kinsoku").
fn closes(c: char) -> bool {
    matches!(c, '，' | '。' | '、' | '；' | '：' | '！' | '？' | '）' | '」' | '』' | '】' | '》' | '〉' | '〕' | '”' | '’' | '…' | '．' | '・' | 'ー' | '～' | ',' | '.' | ';' | ':' | '!' | '?' | ')' | ']' | '}')
}

/// A paragraph's pieces for wrapping: a run of spaces, or a word. A word
/// is a run of other characters, across style runs ("**bold**text" is one
/// word, two segments), or one CJK character, which a line may break
/// around.
#[derive(Debug, PartialEq)]
enum Piece<S> {
    Space,
    Word(Vec<(String, S)>),
}

fn pieces<S: Copy + PartialEq>(runs: &[(&str, S)]) -> Vec<Piece<S>> {
    let mut out: Vec<Piece<S>> = Vec::new();
    // Whether the last piece is a word that takes more characters.
    let mut open = false;
    for &(text, style) in runs {
        for c in text.chars() {
            if c.is_whitespace() {
                open = false;
                if !matches!(out.last(), Some(Piece::Space)) {
                    out.push(Piece::Space);
                }
            } else if breaks_anywhere(c) {
                open = false;
                out.push(Piece::Word(vec![(c.to_string(), style)]));
            } else if let (true, Some(Piece::Word(segments))) = (open, out.last_mut()) {
                match segments.last_mut() {
                    Some((last, s)) if *s == style => last.push(c),
                    _ => segments.push((c.to_string(), style)),
                }
            } else {
                out.push(Piece::Word(vec![(c.to_string(), style)]));
                open = true;
            }
        }
    }
    out
}

/// One paragraph of styled runs wrapped to `max_w` by `measure` (a
/// string's width in a style): lines break at spaces (a run of them is
/// one), between CJK characters, and inside a word longer than a line;
/// never before closing punctuation. Each line is its runs, adjacent ones
/// of one style merged. No lines for an empty paragraph.
pub fn wrap_styled<S: Copy + PartialEq>(runs: &[(&str, S)], max_w: f64, measure: impl FnMut(&str, S) -> f64) -> Vec<Vec<(String, S)>> {
    wrap_styled_spaced(runs, max_w, measure).into_iter().map(|(line, _)| line).collect()
}

/// As [`wrap_styled`], each line with whether the break before it took a
/// space: text copied across the break gets it back. A break between CJK
/// characters or inside a long word took none.
pub fn wrap_styled_spaced<S: Copy + PartialEq>(runs: &[(&str, S)], max_w: f64, measure: impl FnMut(&str, S) -> f64) -> Vec<(Vec<(String, S)>, bool)> {
    wrap_styled_spaced_between(runs, max_w, measure, |before, _| before)
}

/// As [`wrap_styled_spaced`], a space between two words in the style
/// `between(before, after)` picks from theirs; [`wrap_styled_spaced`]'s is the
/// earlier word's.
pub fn wrap_styled_spaced_between<S: Copy + PartialEq>(runs: &[(&str, S)], max_w: f64, mut measure: impl FnMut(&str, S) -> f64, between: impl Fn(S, S) -> S) -> Vec<(Vec<(String, S)>, bool)> {
    fn push<S: PartialEq>(line: &mut Vec<(String, S)>, text: &str, style: S) {
        match line.last_mut() {
            Some((last, s)) if *s == style => last.push_str(text),
            _ => line.push((text.to_string(), style)),
        }
    }
    let mut lines = Vec::new();
    let mut line: Vec<(String, S)> = Vec::new();
    // The break before `line` took a space.
    let mut spaced = false;
    let mut w = 0.0;
    // A space is owed before the next word on this line, in this style.
    let mut space: Option<S> = None;
    let mut last_style: Option<S> = None;
    for piece in pieces(runs) {
        let segments = match piece {
            Piece::Space => {
                space = if line.is_empty() { None } else { last_style };
                continue;
            }
            Piece::Word(segments) => segments,
        };
        if let (Some(before), Some((_, after))) = (space, segments.first()) {
            space = Some(between(before, *after));
        }
        let ww: f64 = segments.iter().map(|(t, s)| measure(t, *s)).sum();
        let gap = space.map_or(0.0, |s| measure(" ", s));
        let lone_closer = matches!(&segments[..], [(t, _)] if { let mut cs = t.chars(); matches!((cs.next(), cs.next()), (Some(c), None) if closes(c)) });
        if !line.is_empty() && w + gap + ww > max_w && !lone_closer {
            lines.push((std::mem::take(&mut line), spaced));
            spaced = space.is_some();
            w = 0.0;
        } else if let (Some(s), false) = (space, line.is_empty()) {
            push(&mut line, " ", s);
            w += gap;
        }
        space = None;
        if line.is_empty() && ww > max_w {
            // Longer than a line: broken between its characters.
            for (text, style) in &segments {
                for c in text.chars() {
                    let mut buf = [0u8; 4];
                    let c_str = c.encode_utf8(&mut buf);
                    let cw = measure(c_str, *style);
                    if !line.is_empty() && w + cw > max_w && !closes(c) {
                        lines.push((std::mem::take(&mut line), spaced));
                        spaced = false;
                        w = 0.0;
                    }
                    push(&mut line, c_str, *style);
                    w += cw;
                }
            }
        } else {
            for (text, style) in &segments {
                push(&mut line, text, *style);
            }
            w += ww;
        }
        last_style = segments.last().map(|(_, s)| *s);
    }
    if !line.is_empty() {
        lines.push((line, spaced));
    }
    lines
}

/// `text` wrapped to `max_w` by `measure` ([`wrap_styled`], one style): a
/// paragraph per line break; blank paragraphs are lines only when
/// `keep_blank`.
pub fn wrap_with(text: &str, max_w: f64, keep_blank: bool, mut measure: impl FnMut(&str) -> f64) -> Vec<String> {
    let mut lines = Vec::new();
    for para in text.split('\n') {
        let para = para.trim_end_matches('\r');
        let wrapped = wrap_styled(&[(para, ())], max_w, |s, _| measure(s));
        if wrapped.is_empty() {
            if keep_blank {
                lines.push(String::new());
            }
            continue;
        }
        lines.extend(wrapped.into_iter().map(|runs| runs.into_iter().map(|(t, _)| t).collect::<String>()));
    }
    lines
}

/// Text being typed, wrapped to `max_w` by `measure` with every character
/// kept: each space stays (a space at a line's end hangs past it, so the
/// caret goes after it at once), a line break makes a line even when blank,
/// and the lines put back together are the text. Lines break before a word
/// that does not fit, between CJK characters, and inside a word longer
/// than a line; never before closing punctuation.
pub fn wrap_exact(text: &str, max_w: f64, mut measure: impl FnMut(&str) -> f64) -> Vec<String> {
    let mut lines = Vec::new();
    for para in text.split('\n') {
        let mut line = String::new();
        let mut w = 0.0;
        let mut word: Option<usize> = None;
        let mut tokens: Vec<&str> = Vec::new();
        for (i, c) in para.char_indices() {
            if c.is_whitespace() || breaks_anywhere(c) {
                if let Some(start) = word.take() {
                    tokens.push(&para[start..i]);
                }
                tokens.push(&para[i..i + c.len_utf8()]);
            } else if word.is_none() {
                word = Some(i);
            }
        }
        if let Some(start) = word {
            tokens.push(&para[start..]);
        }
        for token in tokens {
            let tw = measure(token);
            let mut chars = token.chars();
            let first = chars.next().unwrap_or(' ');
            let single = chars.next().is_none();
            let space = first.is_whitespace();
            if !space && !line.is_empty() && w + tw > max_w && !(single && closes(first)) {
                lines.push(std::mem::take(&mut line));
                w = 0.0;
            }
            if !space && line.is_empty() && tw > max_w {
                for c in token.chars() {
                    let mut buf = [0u8; 4];
                    let c_str = c.encode_utf8(&mut buf);
                    let cw = measure(c_str);
                    if !line.is_empty() && w + cw > max_w && !closes(c) {
                        lines.push(std::mem::take(&mut line));
                        w = 0.0;
                    }
                    line.push(c);
                    w += cw;
                }
            } else {
                line.push_str(token);
                w += tw;
            }
        }
        lines.push(line);
    }
    lines
}

#[cfg(test)]
mod wrap_tests {
    use super::*;

    /// A width per character: 1 for Latin, 2 for CJK (as full-width text).
    fn width(s: &str) -> f64 {
        s.chars().map(|c| if breaks_anywhere(c) { 2.0 } else { 1.0 }).sum()
    }

    #[test]
    fn latin_text_breaks_at_spaces_and_a_long_word_between_its_letters() {
        assert_eq!(wrap_with("the quick brown fox", 10.0, false, width), ["the quick", "brown fox"]);
        assert_eq!(wrap_with("a  b", 10.0, false, width), ["a b"], "a run of spaces is one");
        assert_eq!(wrap_with("https://example.com/x", 8.0, false, width), ["https://", "example.", "com/x"]);
    }

    #[test]
    fn chinese_breaks_between_characters_but_never_before_a_closing_mark() {
        assert_eq!(wrap_with("你好世界再见", 6.0, false, width), ["你好世", "界再见"]);
        // "，" would start the second line: it stays on the first.
        assert_eq!(wrap_with("你好世，再见", 6.0, false, width), ["你好世，", "再见"]);
        // Latin words and CJK mix with no space between them.
        assert_eq!(wrap_with("用OctoSense发送", 12.0, false, width), ["用OctoSense", "发送"]);
    }

    /// A copy across a line's break gets back the space the break took,
    /// and nothing where the break took none (CJK, a long word).
    #[test]
    fn each_wrapped_line_says_whether_its_break_took_a_space() {
        let spaced = |text: &str, w: f64| -> Vec<(String, bool)> {
            wrap_styled_spaced(&[(text, ())], w, |s, _| width(s)).into_iter().map(|(runs, sp)| (runs.into_iter().map(|(t, _)| t).collect(), sp)).collect()
        };
        assert_eq!(spaced("aaa bbb", 5.0), [("aaa".into(), false), ("bbb".into(), true)]);
        assert_eq!(spaced("你好世界再见", 6.0), [("你好世".into(), false), ("界再见".into(), false)]);
        assert_eq!(spaced("abcdefgh", 4.0), [("abcd".into(), false), ("efgh".into(), false)]);
        assert_eq!(spaced("ab cdefghij", 4.0), [("ab".into(), false), ("cdef".into(), true), ("ghij".into(), false)]);
    }

    /// A space takes the earlier word's style, or the one `between` picks:
    /// after inline code, the words' own, so the chip ends where its words do.
    #[test]
    fn a_space_between_two_styles_takes_the_one_chosen() {
        let runs = [("with ", false), ("one", true), (" line", false)];
        let line = |between: fn(bool, bool) -> bool| wrap_styled_spaced_between(&runs, 40.0, |s, _| width(s), between).remove(0).0;
        assert_eq!(line(|before, _| before), [("with ".to_string(), false), ("one ".to_string(), true), ("line".to_string(), false)]);
        assert_eq!(line(|before, after| before && after), [("with ".to_string(), false), ("one".to_string(), true), (" line".to_string(), false)]);
    }

    /// What is typed is shown as typed: a trailing space at once, a run of
    /// spaces whole, blank lines, and the lines put back are the text.
    #[test]
    fn typed_text_keeps_every_space_and_line() {
        assert_eq!(wrap_exact("hello ", 20.0, width), ["hello "]);
        assert_eq!(wrap_exact("a  b", 20.0, width), ["a  b"]);
        assert_eq!(wrap_exact("aaa bbb", 5.0, width), ["aaa ", "bbb"], "the space hangs at the line's end");
        assert_eq!(wrap_exact("你好世界", 4.0, width), ["你好", "世界"]);
        assert_eq!(wrap_exact("abc\n", 20.0, width), ["abc", ""], "the caret's empty line after a break");
        assert_eq!(wrap_exact("", 20.0, width), [""]);
        let typed = "one two  三四，五 https://example.com/very/long\n\nend ";
        assert_eq!(wrap_exact(typed, 9.0, width).concat(), typed.replace('\n', ""), "nothing typed is lost");
    }

    #[test]
    fn paragraphs_are_lines_and_blank_ones_only_when_asked() {
        assert_eq!(wrap_with("one\n\ntwo", 10.0, false, width), ["one", "two"]);
        assert_eq!(wrap_with("one\n\ntwo", 10.0, true, width), ["one", "", "two"]);
        assert_eq!(wrap_with("one\r\ntwo\n", 10.0, true, width), ["one", "two", ""], "a trailing break is a new, empty line");
    }
}

