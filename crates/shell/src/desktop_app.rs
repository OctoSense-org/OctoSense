//! Desktop style orchestration. Application state stays in the existing clients;
//! shell presentation and the compositor's frozen framebuffer change together.
use crate::desk::ChromeHit;
use crate::desktop::{dark_chrome, DesktopShelf, DesktopStyle, ShelfHit, SPECS};
use crate::*;

/// Match the browser's initial page palette: light Omarchy themes, classic
/// desktops that have no dark variant, and each style's selected appearance.
pub(super) fn browser_appearance(style: DesktopStyle, dark: bool, omarchy_source: &str) -> bool {
    if style == DesktopStyle::Omarchy {
        return scan_theme_color(omarchy_source, "background")
            .map(|c| 0.2126*c.x + 0.7152*c.y + 0.0722*c.z < 0.5)
            .unwrap_or(true);
    }
    dark_chrome(style, dark)
}

/// The bar's parent strip: transparent under glass, so the material sits
/// on the wallpaper with no flat wash beneath; the theme ground otherwise.
pub(super) fn bar_strip_color(material: &shell::MaterialTokens, ground: Vec4f) -> Vec4f {
    if material.is_glass() { Vec4f::default() } else { ground }
}

impl App {
    /// What a style's sheet says the chrome paints with: its material and
    /// its palette roles, for `WmState` to carry and the desk and kits to
    /// read. Startup and every switch come through here, so a sheet that
    /// grows a material block or a role is honoured wherever it loads; a
    /// material line that does not read is logged and the rest still applies.
    pub(super) fn chrome_from_sheet(sheet: &desktop_style::StyleSheet) -> (shell::MaterialTokens, theme::StyleRoles) {
        let (material, problems) = theme::scan_material(&sheet.theme);
        for problem in &problems {
            log!("wm: style {} material {}", sheet.name, problem);
        }
        (material, theme::scan_style_roles(&sheet.theme))
    }

    /// Hand the material to every shell surface. Nothing is stored here —
    /// `WmState.material` already holds it — and nothing redraws: the
    /// callers redraw everything after. The bar's parent strip is the one
    /// fill outside a kit: under glass it goes transparent so the material
    /// sits on the wallpaper with no flat wash beneath; under flat it is
    /// `mod.wm_theme.background` again, as the DSL resolved it.
    pub(super) fn apply_material_to_chrome(&mut self, cx: &mut Cx, material: shell::MaterialTokens, palette: Option<shell::ShellPalette>) {
        if let Some(mut w) = self.shell_bar(cx).borrow_mut::<shell::bar::ShellBar>() {
            w.set_material(material, palette);
        }
        if let Some(mut w) = self.ui.widget(cx, ids!(shell_menu)).borrow_mut::<ShellMenu>() {
            w.set_material(material, palette);
        }
        if let Some(mut w) = self.ui.widget(cx, ids!(shell_panel)).borrow_mut::<shell::panels::ShellPanel>() {
            w.set_material(material, palette);
        }
        if let Some(mut w) = self.ui.widget(cx, ids!(shell_notes)).borrow_mut::<shell::notifications::ShellNotifications>() {
            w.set_material(material, palette);
        }
        if let Some(mut w) = self.ui.widget(cx, ids!(shell_osd)).borrow_mut::<shell::osd::ShellOsd>() {
            w.set_material(material, palette);
        }
        if let Some(mut w) = self.ui.widget(cx, ids!(shell_glance)).borrow_mut::<crate::glance_panel::ShellGlancePanel>() {
            w.set_material(material, palette);
        }
        if let Some(mut w) = self.ui.widget(cx, ids!(shell_glance_sheet)).borrow_mut::<crate::glance_sheet::ShellGlanceSheet>() {
            w.set_material(material, palette);
        }
        // The chat panes: the system chat and "Ask <app>".
        for pane in [ids!(shell_system_chat), ids!(shell_app_chat)] {
            if let Some(mut w) = self.ui.widget(cx, pane).borrow_mut::<crate::system_chat::view::ShellSystemChat>() {
                w.set_material(material, palette);
            }
        }
        // The approval sheets and the Approvals page, after the chat panes
        // in the tree: lifted with the same material, they stay over them.
        if let Some(mut w) = self.ui.widget(cx, ids!(shell_approvals)).borrow_mut::<crate::approvals::view::ShellApprovals>() {
            w.set_material(material, palette);
        }
        if let Some(mut w) = self.ui.widget(cx, ids!(shell_approvals_settings)).borrow_mut::<crate::approvals::settings_page::ShellApprovalsSettings>() {
            w.set_material(material, palette);
        }
        if let Some(mut w) = self.ui.widget(cx, ids!(shell_ai_pane)).borrow_mut::<ShellAiPane>() {
            w.set_material(material);
        }
        let bar_strip = bar_strip_color(&material, self.state_mut().bar_ground);
        let mut bar = self.bar_strip(cx);
        script_apply_eval!(cx, bar, { draw_bg +: { color: #(bar_strip) } });
    }

    pub(super) fn set_desktop_style(&mut self, cx: &mut Cx, style: DesktopStyle) {
        let previous = self.state_mut().style.target;
        let changes_size = previous.mobile() != style.mobile() || (style.mobile() && previous != style);
        self.close_shell_menu(cx);
        if let Some(mut scene) = self
            .ui
            .widget(cx, ids!(scene))
            .borrow_mut::<scene::WmScene>()
        {
            if changes_size { scene.cut(cx); } else { scene.transition(cx); }
        }
        self.drag = None;
        self.div_drag = None;
        self.state_mut().snap.clear();
        cx.stop_timer(self.snap_hover_timer);
        let area = self.desk_area(cx);
        let dark = self.state_mut().style.dark;
        let phone_theme = self.state_mut().phone.theme.filter(|_| style.mobile());
        let sheet = phone_theme.map(|choice| choice.sheet(style, dark))
            .unwrap_or_else(|| octosense::style::load_sheet(style, dark));
        if let Some(mut desk) = self.desk(cx).borrow_mut::<WmDesk>() {desk.set_startup_style(cx, &sheet);}
        let sheet_name = if style == DesktopStyle::OctoSense {
            if dark { "octosense-dark" } else { "octosense" }.to_string()
        } else { sheet.name.clone() };
        // New child processes need the recognized upstream family at startup.
        // Once connected, they receive the full custom palette too.
        host::set_child_env("MAKEPAD_WIDGET_STYLE", std::ffi::OsStr::new(&sheet.name));
        app_icon::install(cx, style.framework(), &sheet.icons);
        let (material, roles) = Self::chrome_from_sheet(&sheet);
        let state = self.state_mut();
        state.material = material;
        state.roles = roles;
        state.dragging.clear();
        state.style.select(style);
        state.phone.shade.dark = dark;
        // Glance cards that name no theme take the shell's mode.
        crate::glance_card::set_dark(dark);
        // So do Splash isolates: upstream's default is Dark, so an app launched under
        // a light desktop came up dark until the next style change restyled it.
        makepad_widgets::widget_async::set_splash_theme(if dark {
            makepad_widgets::widget_async::SplashTheme::Dark
        } else {
            makepad_widgets::widget_async::SplashTheme::Light
        });
        // Toasts draw an app's icon as the dock does, in this style.
        if let Some(mut notes) = self.ui.widget(cx, ids!(shell_notes)).borrow_mut::<crate::shell::notifications::ShellNotifications>() {
            notes.icon_style = style;
        }
        // Extra module windows are a desktop thing: the phone shell's apps are
        // full-screen, so their windows close (the apps hear it, as from a person).
        self.module_host.set_extra_windows(!style.mobile());
        if style.mobile() {
            let windows: Vec<_> = self.module_windows.keys().copied().collect();
            for window in windows {
                self.remove_client(cx, window);
            }
        }
        let state = self.state_mut();
        if changes_size { state.style.step(1.0); }
        state.layout.desktop.enabled = style.floating();
        for c in state.layout.all_clients() {
            state.layout.desktop.ensure(c, area);
        }
        // Send the complete stylesheet, so already-running and warm applications
        // receive exactly the version selected in the WM, even across hosts.
        let json = sheet.to_json();
        for slot in state.clients.values().filter(|slot| slot.ready) {
            if let Some(sender) = &slot.sender {
                send_to_app(sender, vec![StudioToApp::Custom(json.clone())]);
            }
        }
        let palette = phone_theme.map(|choice| choice.palette(dark).shell())
            .or_else(|| (style == DesktopStyle::OctoSense).then(|| theme::scan_shell_palette(&sheet.theme)));
        self.apply_material_to_chrome(cx, material, palette);
        self.module_host.apply_style(cx, &sheet);
        crate::glance_style::select(cx, &sheet);
        self.stylesheet = Some(sheet);
        let omarchy_source = if style == DesktopStyle::Omarchy {
            theme::load_theme_source(&self.state_mut().theme_name)
        } else { String::new() };
        self.refresh_warm_browser_appearance(cx, browser_appearance(style, dark, &omarchy_source));
        self.style_time = 0.0;
        self.style_frame = cx.new_next_frame();
        if let Some(mut menu) = self
            .ui
            .widget(cx, ids!(shell_menu))
            .borrow_mut::<ShellMenu>()
        {
            menu.desktop_style = style;
            menu.dark = dark;
            menu.roles = roles;
        }
        // Wallpaper is part of the framebuffer crossfade. Omarchy retains the
        // selected wallpaper and OctoSense loads its bundled image into the
        // same slot, the spec gradient beneath as the fallback; the other
        // desktop identities have their own ground.
        let has_wallpaper = match style {
            DesktopStyle::Omarchy => {
                // Restore the selected Omarchy raster when returning from
                // another style (a cache hit when it is already decoded).
                self.apply_background(cx, self.background_index)
            }
            DesktopStyle::OctoSense => {
                // Separate cache keys prevent a decoded dark image being reused
                // for the light appearance (or vice versa).
                let (path, bytes) = if dark {
                    ("octosense-bundled/abyssal-currents.png", theme::BUNDLED_OCTOSENSE_WALLPAPER)
                } else {
                    ("octosense-bundled/abyssal-currents-light.png", theme::BUNDLED_OCTOSENSE_LIGHT_WALLPAPER)
                };
                self.ui.image(cx, ids!(bg_image)).load_image_from_data_async(
                    cx, std::path::Path::new(path), std::sync::Arc::new(bytes),
                ).is_ok()
            }
            _ => false,
        };
        self.ui.widget(cx, ids!(bg_image)).set_visible(cx, has_wallpaper);
        let spec = &SPECS[style as usize];
        let pair = if dark && style.supports_dark() { spec.ground_dark } else { spec.ground };
        let to = |(r, g, b)| shell::rgb(r, g, b);
        let (top, bottom) = (to(pair.0), to(pair.1));
        let mut bg = self.ui.widget(cx, ids!(bg_fill));
        script_apply_eval!(cx,bg,{draw_bg +: {color_top: #(top) color_bottom: #(bottom)}});
        self.update_bar(cx);
        self.configure_phone_mode(cx,previous,style);
        self.redraw_all(cx);
        log!(
            "wm: desktop style {} applied to {} clients and {} modules",
            sheet_name,
            self.state_mut().clients.len(),
            self.module_host.len()
        );
    }
    pub(super) fn send_desktop_style(&mut self, client: ClientId) {
        let Some(json) = self.stylesheet.as_ref().map(|s| s.to_json()) else {
            return;
        };
        if let Some(sender) = self
            .state_mut()
            .clients
            .get(&client)
            .filter(|s| s.ready)
            .and_then(|s| s.sender.as_ref())
        {
            send_to_app(sender, vec![StudioToApp::Custom(json)]);
        }
    }
    pub(super) fn refresh_warm_browser_appearance(&mut self, cx: &mut Cx, dark: bool) {
        for client in self.warm_pool.set_browser_appearance(dark) {
            log!("wm: retiring warm browser {} for {} appearance", client, if dark {"dark"} else {"light"});
            self.request_close(cx, client);
        }
        // Normal top-up runs after reaping; no new process overlaps the old
        // profile lock, and pages the user has opened stay in their process.
    }
    pub(super) fn toggle_desktop_appearance(&mut self, cx: &mut Cx) {
        self.state_mut().style.dark = !self.state_mut().style.dark;
        let style = self.state_mut().style.target;
        self.set_desktop_style(cx, style);
    }
    #[cfg(not(mobile_only))]
    pub(super) fn open_style_menu(&mut self, cx: &mut Cx) {
        let anchor = if self.state_mut().style.target.mobile() {
            self.bar_strip(cx).widget(cx, ids!(phone_controls)).borrow::<crate::mobile_surface::PhoneSurface>()
                .and_then(|bar| bar.hit_rect(&crate::mobile::PhoneHit::Style))
        } else {
            self.shell_bar(cx).borrow::<crate::shell::bar::ShellBar>()
                .and_then(|bar| bar.module_rect(BarModule::Style))
        };
        self.open_shell_menu(cx, "desktop", MenuSkin::Menu);
        let active = format!("desktop.{}", self.state_mut().style.target.id());
        if let Some(mut menu) = self.ui.widget(cx, ids!(shell_menu)).borrow_mut::<ShellMenu>() {
            menu.anchor = anchor;
            if let Some(index) = menu.model.rows.iter().position(|row| row.target == active) {
                menu.model.sel = index;
            }
        }
    }
    pub(super) fn toggle_launcher(&mut self, cx: &mut Cx) {
        let open = self
            .ui
            .widget(cx, ids!(shell_menu))
            .borrow::<ShellMenu>()
            .is_some_and(|m| m.is_open());
        if open {
            self.close_shell_menu(cx);
        } else {
            let path = match self.state_mut().style.target {
                DesktopStyle::Omarchy => "",
                DesktopStyle::Windows2000 => "start",
                DesktopStyle::NextStep => "workspace",
                _ => "apps",
            };
            self.open_shell_menu(cx, path, MenuSkin::Launcher);
        }
    }
    fn minimize_desktop(&mut self, cx: &mut Cx, client: ClientId) {
        let layout = &mut self.state_mut().layout;
        if let Some(w) = layout.desktop.get_mut(client) {
            w.minimized = true;
        }
        let next = layout
            .desktop
            .windows
            .iter()
            .rev()
            .find(|w| !w.minimized && layout.workspace_of(w.client) == Some(layout.active))
            .map(|w| w.client);
        layout.workspaces[layout.active].focus = next;
        if let Some(next) = next {
            self.focus_client(cx, next);
        }
        self.update_bar(cx);
        self.redraw_all(cx);
    }
    /// macOS's green button: the window covers the desk, the top bar and a
    /// floating dock hide until the pointer comes to their edge, and the
    /// same press brings it back (`DesktopWindow::fullscreen`).
    fn fullscreen_desktop(&mut self, cx: &mut Cx, client: ClientId) {
        if let Some(w) = self.state_mut().layout.desktop.get_mut(client) {
            w.fullscreen = !w.fullscreen;
            w.minimized = false;
        }
        self.focus_client(cx, client);
        self.redraw_all(cx);
    }
    fn maximize_desktop(&mut self, cx: &mut Cx, client: ClientId) {
        if let Some(w) = self.state_mut().layout.desktop.get_mut(client) {
            w.maximized = !w.maximized;
            w.minimized = false;
        }
        self.focus_client(cx, client);
        self.redraw_all(cx);
    }
    pub(super) fn apply_snap(&mut self, cx: &mut Cx, client: ClientId, zone: crate::snap::Zone) {
        if let Some(w)=self.state_mut().layout.desktop.get_mut(client) {
            w.maximized=zone==crate::snap::Zone::Maximize;
            w.snap=(!w.maximized).then_some(zone);
            w.minimized=false;
        }
        self.state_mut().snap.clear();
        self.focus_client(cx,client);
        self.redraw_all(cx);
        log!("wm: snapped client {} to {:?}",client,zone);
    }
    pub(super) fn snap_event(&mut self, cx: &mut Cx, event: &Event) -> bool {
        if self.state_mut().style.target!=DesktopStyle::Windows || self.drag.is_some() || self.div_drag.is_some() {return false;}
        if let Some(client)=self.state_mut().snap.picker.as_ref().map(|p|p.client) {
            let state=self.state_mut();
            if state.layout.workspace_of(client)!=Some(state.layout.active) || state.layout.desktop.minimized(client) {
                state.snap.clear();cx.stop_timer(self.snap_hover_timer);self.redraw_all(cx);
            }
        }
        if self.snap_hover_timer.is_event(event).is_some() {
            if let Some((client,anchor))=self.state_mut().snap.hovered {
                let area=self.desk_area(cx);
                self.state_mut().snap.picker=Some(crate::snap::Picker::new(client,area,Some(anchor)));
                self.state_mut().snap.area=Some(area);
                self.redraw_all(cx);
            }
            return false;
        }
        if matches!(event,Event::KeyDown(e) if e.key_code==KeyCode::Escape) && self.state_mut().snap.picker.is_some() {
            self.state_mut().snap.clear();cx.stop_timer(self.snap_hover_timer);self.redraw_all(cx);return true;
        }
        let p=match event {Event::MouseMove(e)=>e.abs,Event::MouseDown(e)=>e.abs,Event::MouseUp(e)=>e.abs,_=>return false};
        if matches!(event,Event::MouseDown(_)) {cx.stop_timer(self.snap_hover_timer);}
        let picker=self.state_mut().snap.picker.clone();
        if let Some(picker)=picker {
            if picker.bounds.contains(p) {
                let hit=picker.hit(p);
                if self.state_mut().snap.preview!=hit {self.state_mut().snap.preview=hit;self.redraw_all(cx);}
                if matches!(event,Event::MouseDown(e) if e.button.contains(MouseButton::PRIMARY)) {
                    if let Some(zone)=hit {self.apply_snap(cx,picker.client,zone);}
                }
                return true;
            }
            let on_anchor=self.state_mut().snap.hovered.is_some_and(|(client,r)|client==picker.client && r.contains(p));
            if (!picker.near(p) && !on_anchor) || matches!(event,Event::MouseDown(_)) {
                self.state_mut().snap.clear();self.redraw_all(cx);
            }
        }
        let hovered=self.desk(cx).borrow::<WmDesk>().and_then(|desk| {
            let (client,hit)=desk.chrome_hit(p)?;
            (hit==ChromeHit::Maximize).then(|| desk.chrome_button_rect(client,hit).map(|r|(client,r))).flatten()
        });
        if self.state_mut().snap.hovered!=hovered {
            cx.stop_timer(self.snap_hover_timer);
            self.state_mut().snap.hovered=hovered;
            if hovered.is_some() && matches!(event,Event::MouseMove(_)) {self.snap_hover_timer=cx.start_timeout(0.45);}
        }
        false
    }
    fn activate_shelf(&mut self, cx: &mut Cx, hit: ShelfHit) {
        match hit {
            ShelfHit::Launcher => self.toggle_launcher(cx),
            // The system chat, as F8 opens it (#143).
            ShelfHit::Assistant => {
                crate::system_chat::toggle();
                crate::app_chat::focus(!crate::system_chat::is_open());
                self.system_chat_changed(cx);
            }
            ShelfHit::App(app) => {
                let existing = {
                    let s = self.state_mut();
                    s.layout
                        .desktop
                        .windows
                        .iter()
                        .rev()
                        .find(|w| s.clients.get(&w.client).is_some_and(|c| c.app == app))
                        .map(|w| w.client)
                };
                if let Some(c) = existing {
                    self.restore_desktop(cx, c);
                } else {
                    self.launch_app(cx, &app);
                }
            }
            ShelfHit::Window(c) => {
                if self.state_mut().layout.focused_client() == Some(c)
                    && !self.state_mut().layout.desktop.minimized(c)
                {
                    self.minimize_desktop(cx, c);
                } else {
                    self.restore_desktop(cx, c);
                }
            }
            ShelfHit::ShowDesktop => {
                let layout = &mut self.state_mut().layout;
                let clients = layout.clients_on(layout.active);
                let hide = clients.iter().any(|c| !layout.desktop.minimized(*c));
                for c in clients {
                    if let Some(w) = layout.desktop.get_mut(c) {
                        w.minimized = hide;
                    }
                }
                self.redraw_all(cx);
            }
        }
    }
    fn restore_desktop(&mut self, cx: &mut Cx, client: ClientId) {
        if let Some(w) = self.state_mut().layout.desktop.get_mut(client) {
            w.minimized = false;
        }
        self.state_mut().layout.raise_float(client);
        self.focus_client(cx, client);
        self.redraw_all(cx);
    }
    pub(super) fn desktop_key(&mut self, cx: &mut Cx, e: &KeyEvent) -> bool {
        let style = self.state_mut().style.target;
        if !style.floating() {
            return false;
        }
        if e.key_code == KeyCode::Escape && e.modifiers.control {
            self.toggle_launcher(cx);
            return true;
        }
        if e.key_code == KeyCode::F4 && e.modifiers.alt {
            if let Some(c) = self.state_mut().layout.focused_client() {
                self.request_close(cx, c);
            }
            return true;
        }
        if !super_chord(&e.modifiers) {
            return false;
        }
        // The macOS family has no show-desktop: OctoSense shares the dock.
        if e.key_code == KeyCode::KeyD && !style.mac_family() {
            self.activate_shelf(cx, ShelfHit::ShowDesktop);
            return true;
        }
        let Some(client) = self.state_mut().layout.focused_client() else {
            return false;
        };
        if e.key_code == KeyCode::KeyM {
            self.minimize_desktop(cx, client);
            return true;
        }
        if style == DesktopStyle::Windows {
            match e.key_code {
                KeyCode::KeyZ => {
                    let area=self.desk_area(cx);
                    let anchor=self.desk(cx).borrow::<WmDesk>().and_then(|d|d.chrome_button_rect(client,ChromeHit::Maximize));
                    self.state_mut().snap.picker=Some(crate::snap::Picker::new(client,area,anchor));
                    self.state_mut().snap.area=Some(area);
                    self.redraw_all(cx);
                }
                KeyCode::ArrowUp => self.maximize_desktop(cx, client),
                KeyCode::ArrowDown => {
                    if self
                        .state_mut()
                        .layout
                        .desktop
                        .get(client)
                        .is_some_and(|w| w.maximized)
                    {
                        self.maximize_desktop(cx, client);
                    } else {
                        self.minimize_desktop(cx, client);
                    }
                }
                KeyCode::ArrowLeft | KeyCode::ArrowRight => {
                    self.apply_snap(cx,client,if e.key_code==KeyCode::ArrowRight {crate::snap::Zone::Right}else{crate::snap::Zone::Left});
                }
                _ => return false,
            }
            return true;
        }
        false
    }
    /// Called before child input dispatch; coordinates are from the last drawn
    /// frame, including the interpolated title bar and shelf rectangles.
    pub(super) fn desktop_pointer(&mut self, cx: &mut Cx, event: &Event) -> bool {
        if self.drag.is_some() || self.div_drag.is_some() {
            return false;
        }
        let p = match event {
            Event::MouseDown(e) => e.abs,
            Event::MouseMove(e) => e.abs,
            Event::MouseUp(e) => e.abs,
            Event::Scroll(e) => e.abs,
            _ => return false,
        };
        // A menu a hiding strip opened keeps that strip out: the launcher the
        // dock, a bar menu the top of a full-screen window.
        let menu = self.ui.widget(cx, ids!(shell_menu)).borrow::<ShellMenu>().map(|m| (m.model.open, m.model.skin));
        let held = matches!(menu, Some((true, MenuSkin::Launcher)));
        let bar_menu = matches!(menu, Some((true, MenuSkin::Menu)));
        // While an app presents (`WmState::presentation`), no edge brings
        // anything out: Esc and the app's own exit are the ways out.
        let presenting = self.state.as_ref().is_some_and(|s| s.presentation.is_some());
        let shelf = self.ui.widget(cx, ids!(desktop_shelf));
        let (hit, inside) = if let Some(mut s) = shelf.borrow_mut::<DesktopShelf>() {
            s.hover_at(cx, p);
            s.auto_hide_pointer(cx, (!presenting).then_some(p), held && !presenting);
            (s.hit(p), s.contains(p))
        } else {
            (None, false)
        };
        // The top of a full-screen window comes out at the top edge: its
        // title bar, as macOS shows it with the menu bar.
        if self.front_fullscreen {
            let screen = self.desk(cx).borrow::<WmDesk>().map(|d| d.desk_rect).unwrap_or_default();
            // The bar coming out with it, then the title bar.
            let depth = self.state_mut().top_bar + self.state_mut().style.target.title_height();
            let wants = bar_menu || crate::desktop::top_pointer_wants(p, screen, depth, self.top_edge.out);
            self.top_edge.want(cx, wants && !presenting);
        }
        let chrome_hit = self.desk(cx).borrow_mut::<WmDesk>()
            .and_then(|mut d| d.chrome_pointer(cx, (!inside).then_some(p)));
        if let Event::MouseUp(e) = event {
            if e.button.contains(MouseButton::PRIMARY) {
                let pressed = self.desk(cx).borrow_mut::<WmDesk>()
                    .and_then(|mut d| d.release_chrome(cx));
                if let Some((client, control)) = pressed {
                    if chrome_hit == Some((client, control)) {
                        match control {
                            ChromeHit::Close => self.request_close(cx, client),
                            ChromeHit::Minimize => self.minimize_desktop(cx, client),
                            // macOS's green button makes the window full
                            // screen; with Option it zooms (maximizes).
                            ChromeHit::Maximize
                                if self.state_mut().style.target.mac_family() && !e.modifiers.alt =>
                            {
                                self.fullscreen_desktop(cx, client)
                            }
                            ChromeHit::Maximize => self.maximize_desktop(cx, client),
                            _ => {}
                        }
                    }
                    return true;
                }
            }
        }
        if inside {
            if let Event::MouseDown(e) = event {
                if e.button.contains(MouseButton::PRIMARY) {
                    if let Some(hit) = hit {
                        self.activate_shelf(cx, hit);
                    }
                }
            }
            return true;
        }
        if !self.state_mut().style.target.floating() {
            return false;
        }
        if self.state_mut().style.target == DesktopStyle::NextStep {
            if let Event::MouseDown(e) = event {
                let (on_desktop, over_window) = self.desk(cx).borrow::<WmDesk>()
                    .map(|d| (d.desk_rect.contains(p), d.window_at(p).is_some()))
                    .unwrap_or((false, false));
                if e.button.contains(MouseButton::SECONDARY)
                    && on_desktop
                    && (chrome_hit.is_some() || !over_window)
                {
                    if let Some(mut menu) = self.ui.widget(cx, ids!(shell_menu)).borrow_mut::<ShellMenu>() {
                        menu.open_next_popup(cx, p);
                    }
                    self.redraw_all(cx);
                    return true;
                }
            }
        }
        let hit = chrome_hit;
        if let Event::MouseMove(_) = event {
            if let Some((_, hit)) = hit {
                cx.set_cursor(match hit {
                    ChromeHit::Resize(0, _) => MouseCursor::NsResize,
                    ChromeHit::Resize(_, 0) => MouseCursor::EwResize,
                    ChromeHit::Resize(x, y) if x == y => MouseCursor::NwseResize,
                    ChromeHit::Resize(_, _) => MouseCursor::NeswResize,
                    _ => MouseCursor::Default,
                });
            }
        }
        if let Event::MouseDown(e) = event {
            if e.button.contains(MouseButton::PRIMARY) {
                if let Some((client, hit)) = hit {
                    match hit {
                        ChromeHit::Close | ChromeHit::Minimize | ChromeHit::Maximize => {
                            if let Some(mut desk) = self.desk(cx).borrow_mut::<WmDesk>() {
                                desk.press_chrome(cx, (client, hit));
                            }
                        }
                        // A full-screen window's title bar neither moves nor
                        // zooms it; its buttons still work.
                        ChromeHit::Title if self.state_mut().layout.is_fullscreen(client) => {}
                        ChromeHit::Title => {
                            let double = self.title_press.is_some_and(|(c, time, pos)| {
                                c == client && e.time - time < 0.35 && (pos - p).length() < 5.0
                            });
                            self.title_press = Some((client, e.time, p));
                            if double {
                                self.maximize_desktop(cx, client);
                            } else {
                                self.begin_drag_on(cx, client, p, false, false);
                            }
                        }
                        ChromeHit::Resize(x, y) => {
                            self.begin_drag_on(cx, client, p, true, false);
                            if let Some(d) = &mut self.drag {
                                d.resize_x = x != 0;
                                d.resize_y = y != 0;
                                d.grab_left = x < 0;
                                d.grab_top = y < 0;
                            }
                        }
                    }
                    return true;
                }
            }
        }
        hit.is_some()
    }
}

#[cfg(test)]
mod appearance_tests {
    use super::*;
    #[test]
    fn the_bar_strip_is_transparent_only_under_glass() {
        let ground = shell::rgb(26, 27, 38);
        let flat = shell::MaterialTokens::default();
        assert_eq!(bar_strip_color(&flat, ground), ground);
        let glass = shell::MaterialTokens { glass: 1.0, ..flat };
        assert_eq!(bar_strip_color(&glass, ground), Vec4f::default());
        let below = shell::MaterialTokens { glass: 0.49, ..flat };
        assert_eq!(bar_strip_color(&below, ground), ground, "under the glass threshold reads flat");
    }

    #[test]
    fn warm_browser_appearance_matches_classic_and_omarchy_palettes() {
        for style in [DesktopStyle::Windows2000,DesktopStyle::NextStep] {
            assert!(!browser_appearance(style,true,""));
        }
        for style in [DesktopStyle::Macos,DesktopStyle::Windows,DesktopStyle::Ios,DesktopStyle::Android] {
            assert!(browser_appearance(style,true,""));
            assert!(!browser_appearance(style,false,""));
        }
        assert!(browser_appearance(DesktopStyle::Omarchy,false,"background: #121212"));
        assert!(!browser_appearance(DesktopStyle::Omarchy,true,"background: #eeeeee"));
        assert!(!browser_appearance(DesktopStyle::OctoSense,false,""));
        assert!(browser_appearance(DesktopStyle::OctoSense,true,""));
    }
}
