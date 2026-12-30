//! Advisory checks on the exact frame returned by studio.inspect. A valid
//! rectangle only proves layout. It says nothing about the ink inside it.
use serde_json::{json, Value};
use std::collections::HashMap;

// Flag clear failures even for large titles. This isn't a compliance score.
const WARN_BELOW: f64 = 3.0;
type Rgb = [u8; 3];

// WidgetTree geometry records #AARRGGBB from the drawn instances.
enum BgColor {
    Opaque(Rgb),
    Transparent,
    Translucent,
}

fn parse_argb(value: &Value) -> Option<BgColor> {
    let hex = value.as_str()?.strip_prefix('#')?;
    if hex.len() != 8 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let [alpha, r, g, b] = u32::from_str_radix(hex, 16).ok()?.to_be_bytes();
    Some(match alpha {
        255 => BgColor::Opaque([r, g, b]),
        0 => BgColor::Transparent,
        _ => BgColor::Translucent,
    })
}

fn opaque(value: &Value) -> Option<Rgb> {
    match parse_argb(value)? {
        BgColor::Opaque(rgb) => Some(rgb),
        BgColor::Transparent | BgColor::Translucent => None,
    }
}

fn background(node: &Value, by_index: &HashMap<i64, &Value>) -> Option<Rgb> {
    // Filled controls (Button/ButtonFlat/TextInput) paint their own background.
    // A fully transparent control fill falls through to its enclosing View; a
    // translucent fill cannot be skipped.
    if node["kind"] != "Label" {
        if let Some(bg) = node.get("bg") {
            match parse_argb(bg)? {
                BgColor::Opaque(rgb) => return Some(rgb),
                BgColor::Translucent => return None,
                BgColor::Transparent => {}
            }
        }
    }
    let mut parent = node["parent"].as_i64()?;
    for _ in 0..64 {
        let view = by_index.get(&parent)?;
        if view["kind"] != "View" {
            return None;
        }
        if let Some(bg) = view.get("bg") {
            // An explicit translucent layer cannot be skipped.
            return opaque(bg);
        }
        parent = view["parent"].as_i64()?;
    }
    None
}

fn luminance(rgb: Rgb) -> f64 {
    let [r, g, b] = rgb.map(|v| {
        let s = f64::from(v) / 255.0;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

struct Frame<'a> {
    root: &'a Value,
    width: usize,
    height: usize,
    rgba: &'a [u8],
}

impl Frame<'_> {
    // Map logical card coordinates into the frozen, top-left RGBA image.
    // The capture excludes the shell's status bar. Never sample outside it.
    fn axis(&self, node: &Value, pos: &str, size: &str, pixels: usize) -> Option<(usize, usize)> {
        let scale = pixels as f64 / self.root[size].as_f64()?;
        let start = node[pos].as_f64()? - self.root[pos].as_f64()?;
        let a = (start * scale).round();
        let b = ((start + node[size].as_f64()?) * scale).round();
        (0.0 <= a && a < b && b <= pixels as f64).then_some((a as usize, b as usize))
    }

    fn measure(&self, node: &Value, by_index: &HashMap<i64, &Value>) -> Option<f64> {
        let fg = opaque(&node["fg"])?;
        let bg = background(node, by_index)?;
        if node["cw"].as_f64()? < node["w"].as_f64()? || node["ch"].as_f64()? < node["h"].as_f64()? {
            return None;
        }
        let (mut x0, mut x1) = self.axis(node, "x", "w", self.width)?;
        let (mut y0, mut y1) = self.axis(node, "y", "h", self.height)?;
        // Buttons and TextInputs have rounded corners and borders at the
        // outer edge; sample inside them. A corner of radius r is cleared
        // 0.3r in from both edges, and r is at most half the short side, so a
        // sixth of that side clears even a pill, at any pixel density.
        if node["kind"] != "Label" {
            let inset = (x1 - x0).min(y1 - y0) / 6;
            if x0 + inset * 2 < x1 && y0 + inset * 2 < y1 {
                x0 += inset;
                x1 -= inset;
                y0 += inset;
                y1 -= inset;
            }
        }
        // A shader, image or overlaid sibling can invalidate the apparent
        // colors. Look for solid backing and actual ink. Allow antialiasing
        // between them, but give up on unrelated colors. Bound the work
        // even if a generated view has many overlapping full-screen labels.
        let (mut samples, mut backing, mut ink) = (0, 0, 0);
        let axis = (0..3).max_by_key(|&i| fg[i].abs_diff(bg[i]))?;
        let span = f32::from(fg[axis]) - f32::from(bg[axis]);
        for y in (y0..y1).step_by((y1 - y0).div_ceil(24)) {
            for x in (x0..x1).step_by((x1 - x0).div_ceil(48)) {
                let i = (y * self.width + x) * 4;
                let p = &self.rgba[i..i + 4];
                if p[3] != 255 {
                    return None;
                }
                samples += 1;
                if p[..3] == bg {
                    backing += 1;
                } else if (0..3).all(|c| p[c].abs_diff(fg[c]) <= 4) {
                    ink += 1;
                } else {
                    // All channels of an antialiased edge share one coverage.
                    // The channel with most separation estimates it best.
                    if span == 0.0 {
                        return None;
                    }
                    let t = ((f32::from(p[axis]) - f32::from(bg[axis])) / span).clamp(0.0, 1.0);
                    for c in 0..3 {
                        let expected = (1.0 - t) * f32::from(bg[c]) + t * f32::from(fg[c]);
                        if (expected - f32::from(p[c])).abs() > 5.0 {
                            return None;
                        }
                    }
                }
            }
        }
        if samples < 16 || backing * 2 < samples || (ink < 2 && fg != bg) {
            return None;
        }
        let (a, b) = (luminance(fg), luminance(bg));
        Some((a.max(b) + 0.05) / (a.min(b) + 0.05))
    }
}

pub(super) fn inspect(snapshot: &mut Value, width: usize, height: usize, rgba: &[u8]) {
    let nodes = snapshot["geometry"]["widgets"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let by_index: HashMap<_, _> = nodes.iter().filter_map(|n| Some((n["i"].as_i64()?, n))).collect();
    let frame = nodes
        .iter()
        .find(|n| n["kind"] == "Splash" && n["parent"] == -1)
        .filter(|_| width.checked_mul(height).and_then(|n| n.checked_mul(4)) == Some(rgba.len()))
        .map(|root| Frame {
            root,
            width,
            height,
            rgba,
        });
    let (mut checked, mut unknown, mut warnings) = (0, 0, Vec::new());
    let mut controls_unmeasured = 0;
    for node in nodes {
        let kind = node["kind"].as_str().unwrap_or("");
        if !matches!(kind, "Label" | "Button" | "TextInput")
            || !node["text"].as_str().is_some_and(|s| !s.trim().is_empty())
            || node["cw"] == 0
            || node["ch"] == 0
        {
            continue;
        }
        let Some(ratio) = frame.as_ref().and_then(|f| f.measure(node, &by_index)) else {
            // Shader/gradient controls can fail flat-fill sampling without
            // invalidating Label contrast; keep unknown strict for Labels.
            // A control that keeps the theme's face has no plain colours to
            // read either. Count them, so a clean status is not read as
            // covering text nobody measured.
            if kind == "Label" {
                unknown += 1;
            } else {
                controls_unmeasured += 1;
            }
            continue;
        };
        checked += 1;
        if ratio < WARN_BELOW {
            warnings.push(json!({"code":"low_text_contrast", "severity":"warning",
                "i":node["i"], "id":node["id"], "kind":kind,
                "ratio":(ratio*100.).floor()/100.}));
        }
    }
    let low = warnings.len();
    let status = if low > 0 {
        "low_contrast"
    } else if unknown > 0 || checked == 0 {
        "unknown"
    } else {
        "no_low_contrast_found"
    };
    let checks = &mut snapshot["checks"];
    checks["label_contrast"] = json!({"status":status, "checked":checked, "unknown":unknown, "low":low});
    if controls_unmeasured > 0 {
        checks["label_contrast"]["controls_unmeasured"] = json!(controls_unmeasured);
    }
    if let Some(findings) = checks["findings"].as_array_mut() {
        findings.extend(warnings);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn populated() -> Value {
        // Nonzero card offset, nested transparent container, repeated
        // anonymous ids and the populated row's actual Willow QA colors.
        json!({"widgets":[
            {"i":0,"parent":-1,"kind":"Splash","x":10,"y":39,"w":100,"h":80},
            {"i":1,"parent":0,"kind":"View","bg":"#ff10131d"},
            {"i":16,"parent":1,"kind":"View","bg":"#fffffdf9"},
            {"i":17,"parent":16,"kind":"View"},
            {"i":18,"parent":17,"kind":"Label","id":"-","text":"Take the scenic path",
             "x":30,"y":79,"w":60,"h":20,"cw":60,"ch":20,"fg":"#fff7fbff"}
        ]})
    }

    fn frame(ink: [u8; 3]) -> Vec<u8> {
        let mut pixels = [16, 19, 29, 255].repeat(200 * 160);
        for y in 80..120 {
            for x in 40..160 {
                let offset = (y * 200 + x) * 4;
                let rgb = if (x / 7) % 4 == 0 { ink } else { [255, 253, 249] };
                pixels[offset..offset + 3].copy_from_slice(&rgb);
            }
        }
        pixels
    }

    fn check(geometry: &Value, pixels: &[u8]) -> Value {
        let mut snapshot = json!({"checks":super::super::check_geometry(geometry),"geometry":geometry});
        inspect(&mut snapshot, 200, 160, pixels);
        snapshot["checks"].take()
    }

    #[test]
    fn populated_row_warns_without_failing_layout_and_dark_ink_resolves_it() {
        let mut geometry = populated();
        let checks = check(&geometry, &frame([247, 251, 255]));
        assert_eq!(checks["pass"], true);
        assert_eq!(checks["label_contrast"]["status"], "low_contrast");
        assert_eq!(checks["label_contrast"]["low"], 1);
        let warning = &checks["findings"][0];
        assert_eq!(warning["code"], "low_text_contrast");
        assert_eq!(warning["severity"], "warning");
        assert_eq!(warning["i"], 18);
        assert!(warning["ratio"].as_f64().is_some_and(|r| (1.0..1.1).contains(&r)));

        geometry["widgets"][4]["fg"] = json!("#ff08111f");
        let corrected = check(&geometry, &frame([11, 20, 34]));
        assert_eq!(corrected["label_contrast"]["status"], "no_low_contrast_found");
        assert_eq!(corrected["label_contrast"]["checked"], 1);
        assert_eq!(corrected["findings"], json!([]));
    }

    #[test]
    fn mixed_background_is_unknown_even_when_channels_are_between_ink_and_paper() {
        let mut geometry = populated();
        geometry["widgets"][4]["fg"] = json!("#ffff0000");
        geometry["widgets"][2]["bg"] = json!("#ff00ff00");
        let mut pixels = frame([255, 0, 0]);
        for p in pixels.chunks_exact_mut(4) {
            if p[..3] == [255, 253, 249] {
                p[..3].copy_from_slice(&[0, 255, 0]);
            }
        }
        assert_eq!(
            check(&geometry, &pixels)["label_contrast"]["status"],
            "low_contrast"
        );
        for y in 80..90 {
            for x in 40..160 {
                let start = (y * 200 + x) * 4;
                pixels[start..start + 3].copy_from_slice(&[0, 0, 0]);
            }
        }
        assert_eq!(check(&geometry, &pixels)["label_contrast"]["status"], "unknown");
    }

    #[test]
    fn empty_or_uncertain_label_colors_never_certify_readability() {
        let pale = frame([247, 251, 255]);
        for (node, key, value) in [
            (4, "fg", Value::Null),
            (4, "fg", json!("#f7fbff")),
            (4, "fg", json!("#80f7fbff")),
            (4, "fg", json!("#ff08111f")),
            (2, "bg", json!("#80fffdf9")),
            (2, "bg", json!("#ff10131d")),
            (3, "parent", json!(17)),
            (4, "parent", json!(123)),
            (4, "cw", json!(0)),
            (4, "text", json!(" ")),
        ] {
            let mut g = populated();
            g["widgets"][node][key] = value;
            let checks = check(&g, &pale);
            assert_eq!(checks["label_contrast"]["status"], "unknown", "{g}");
            assert_eq!(checks["label_contrast"]["checked"], 0);
        }
        for pixels in [&[][..], &pale[..200], &frame([8, 17, 31])] {
            assert_eq!(check(&populated(), pixels)["label_contrast"]["status"], "unknown");
        }
    }

    #[test]
    fn button_and_text_input_low_contrast_uses_own_opaque_fill_or_transparent_fallback() {
        let mut geometry = json!({"widgets":[
            {"i":0,"parent":-1,"kind":"Splash","x":10,"y":39,"w":100,"h":80},
            {"i":1,"parent":0,"kind":"View","bg":"#fffffdf9"},
            {"i":2,"parent":1,"kind":"Button","id":"save","text":"Save",
             "x":30,"y":79,"w":60,"h":48,"cw":60,"ch":48,
             "fg":"#fff7fbff","bg":"#fffffdf9"}
        ]});
        // Frame with height >= 48 logical (200x160 @ 2x -> y 80..176 capped to 80..120; use h:20 inside 80h frame and filter by code).
        geometry["widgets"][2]["h"] = json!(20);
        geometry["widgets"][2]["ch"] = json!(20);
        let checks = check(&geometry, &frame([247, 251, 255]));
        assert_eq!(checks["label_contrast"]["status"], "low_contrast");
        assert_eq!(checks["label_contrast"]["low"], 1);
        let contrast_finding = checks["findings"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["code"] == "low_text_contrast")
            .unwrap();
        assert_eq!(contrast_finding["kind"], "Button");
        assert_eq!(contrast_finding["id"], "save");

        // Transparent Button/TextInput fill falls back to enclosing View bg.
        geometry["widgets"][2]["kind"] = json!("TextInput");
        geometry["widgets"][2]["id"] = json!("amount");
        geometry["widgets"][2]["bg"] = json!("#00000000");
        let ti_checks = check(&geometry, &frame([247, 251, 255]));
        assert_eq!(ti_checks["label_contrast"]["status"], "low_contrast");
        let ti_finding = ti_checks["findings"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["code"] == "low_text_contrast")
            .unwrap();
        assert_eq!(ti_finding["kind"], "TextInput");

        // Dark ink resolves the contrast warning.
        geometry["widgets"][2]["fg"] = json!("#ff08111f");
        let ok_checks = check(&geometry, &frame([11, 20, 34]));
        assert_eq!(ok_checks["label_contrast"]["status"], "no_low_contrast_found");
        assert!(!ok_checks["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["code"] == "low_text_contrast"));
    }

    #[test]
    fn a_pill_button_is_measured_at_three_pixels_a_point() {
        // 120 by 60 points drawn at 3x. The button is a pill 100 by 40
        // points: its corners curve 60 pixels in from each end.
        let (width, height) = (360usize, 180usize);
        let (page, face, ink) = ([255u8, 253, 249], [20u8, 30, 60], [40u8, 50, 80]);
        let mut pixels = [page[0], page[1], page[2], 255].repeat(width * height);
        let (left, top, right, bottom, radius) = (30f64, 30f64, 330f64, 150f64, 60f64);
        for y in 0..height {
            for x in 0..width {
                let (fx, fy) = (x as f64 + 0.5, y as f64 + 0.5);
                if fx < left || fx > right || fy < top || fy > bottom {
                    continue;
                }
                let nearest = fx.clamp(left + radius, right - radius);
                if (fx - nearest).hypot(fy - (top + radius)) > radius {
                    continue;
                }
                let lettering = (70..110).contains(&y) && (100..260).contains(&x) && (x / 7) % 4 == 0;
                let offset = (y * width + x) * 4;
                pixels[offset..offset + 3].copy_from_slice(if lettering { &ink } else { &face });
            }
        }
        let geometry = json!({"widgets":[
            {"i":0,"parent":-1,"kind":"Splash","x":0,"y":0,"w":120,"h":60},
            {"i":1,"parent":0,"kind":"View","bg":"#fffffdf9"},
            {"i":2,"parent":1,"kind":"Button","id":"-","text":"Save",
             "x":10,"y":10,"w":100,"h":40,"cx":10,"cy":10,"cw":100,"ch":40,
             "fg":"#ff283250","bg":"#ff141e3c"}
        ]});
        let mut snapshot = json!({"checks":super::super::check_geometry(&geometry),"geometry":geometry});
        inspect(&mut snapshot, width, height, &pixels);
        let contrast = &snapshot["checks"]["label_contrast"];
        assert_eq!(contrast["checked"], 1, "{contrast}");
        assert_eq!(contrast["status"], "low_contrast", "{contrast}");
        assert!(contrast.get("controls_unmeasured").is_none(), "{contrast}");
    }

    #[test]
    fn a_control_nobody_could_measure_is_counted() {
        // A button that keeps the theme's face has no plain colours to read.
        let mut geometry = populated();
        geometry["widgets"].as_array_mut().unwrap().push(json!(
            {"i":19,"parent":17,"kind":"Button","id":"-","text":"Add",
             "x":30,"y":99,"w":60,"h":20,"cx":30,"cy":99,"cw":60,"ch":20}
        ));
        geometry["widgets"][4]["fg"] = json!("#ff08111f");
        let checks = check(&geometry, &frame([11, 20, 34]));
        // The label's own result stands, and the button is not hidden in it.
        assert_eq!(checks["label_contrast"]["status"], "no_low_contrast_found");
        assert_eq!(checks["label_contrast"]["checked"], 1);
        assert_eq!(checks["label_contrast"]["controls_unmeasured"], 1);
    }
}
