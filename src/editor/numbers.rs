//! The number rows in pills: what each shows, its range and step, and
//! setting it exactly (typed) or by nudges (dragged or scrolled).

use super::{
    Control, Editor, MAX_RENDER, MIN_RENDER, Side, TOO_BIG,
    scene_tools::MAX_COPIES,
    terrain_edit::band_mut,
    text_edit::{solid, solid_mut},
};
use crate::scene::{LampShape, ObjectKind, Shape};

/// A number row: its step and range in the units it shows; the scene keeps
/// `shown / scale`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Num {
    pub step: f32,
    pub lo: f32,
    pub hi: f32,
    /// 100 for amounts shown as percent.
    pub scale: f32,
}

const fn num(step: f32, lo: f32, hi: f32) -> Num {
    Num {
        step,
        lo,
        hi,
        scale: 1.0,
    }
}

const PERCENT: Num = Num {
    step: 1.0,
    lo: 0.0,
    hi: 100.0,
    scale: 100.0,
};

/// The row for `c`, if `c` is a number.
pub fn spec(c: Control) -> Option<Num> {
    use Control::*;
    Some(match c {
        PosX | PosY | PosZ => num(0.1, -10_000.0, 10_000.0),
        TurnX | TurnY | TurnZ => num(1.0, -360.0, 360.0),
        SizeX | SizeY | SizeZ => num(0.1, 0.001, 10_000.0),
        Fov => num(1.0, 10.0, 120.0),
        SunAz => num(1.0, 0.0, 360.0),
        SunEl => num(1.0, -10.0, 90.0),
        SunStrength => num(0.1, 0.0, 10.0),
        Haze | Fog | CloudCover | Ambient | Gloss | Mirror | Clear | Bump => PERCENT,
        FogHeight => num(1.0, 0.0, 1000.0),
        CloudHeight => num(1.0, 1.0, 10_000.0),
        Shine => num(1.0, 1.0, 512.0),
        Bend => num(0.01, 1.0, 2.5),
        PatternScale => num(0.1, 0.01, 1000.0),
        RenderW | RenderH => num(1.0, MIN_RENDER as f32, MAX_RENDER as f32),
        LightStrength => num(0.1, 0.0, 1000.0),
        LightRange => num(0.1, 0.1, 10_000.0),
        LightCone => num(1.0, 5.0, 170.0),
        LightSoftness | ShadowSoftness => num(0.01, 0.0, 1.0),
        LightWidth | LightHeight => num(0.05, 0.05, 50.0),
        GelScale => num(0.05, 0.05, 20.0),
        ReflectionBlur | Aperture | SkyLightAmount => num(0.01, 0.0, 1.0),
        TextureScale | LayerScale(_) => num(0.05, 0.05, 100.0),
        LayerAmount(_) | Patchiness => num(0.01, 0.0, 1.0),
        VolumeDensity => num(0.05, 0.01, 10.0),
        TimeOfDay => num(0.1, 0.0, 24.0),
        SunGlow | MoonPhase | StarDensity | RainbowStrength => num(0.01, 0.0, 1.0),
        CloudThickness => num(1.0, 1.0, 500.0),
        CloudDensity => num(0.001, 0.001, 1.0),
        CloudScale => num(0.1, 0.1, 10.0),
        SunSize => num(0.1, 0.1, 10.0),
        Focus => num(0.1, 0.1, 1000.0),
        TorusMinor => num(0.01, 0.01, 1.0),
        BlobStrength => num(0.05, 0.1, 2.0),
        RockSeed => num(1.0, 0.0, 9999.0),
        RockRoughness | RockSharpness => num(0.01, 0.0, 1.0),
        TreeSeed => num(1.0, 0.0, 9999.0),
        TreeHeight => num(0.1, 0.5, 100.0),
        TreeTrunk => num(0.01, 0.02, 3.0),
        TreeBranches => num(1.0, 1.0, 4.0),
        TreeLeafSize => num(0.05, 0.2, 3.0),
        TreeLeafDensity => num(0.01, 0.0, 1.0),
        Depth => num(0.01, 0.01, 5.0),
        BevelSize(_) => num(0.01, 0.0, 0.2),
        LetterSpacing => num(0.01, -0.3, 1.0),
        LineSpacing => num(0.05, 0.5, 3.0),
        BrushSize | BrushStrength => num(0.01, 0.01, 1.0),
        Roughness | SnowLine => num(0.01, 0.0, 1.0),
        Seed => num(1.0, 0.0, 9999.0),
        ErosionAmount => num(0.05, 0.05, 1.0),
        CliffSlope => num(1.0, 5.0, 85.0),
        Copies => num(1.0, 1.0, MAX_COPIES as f32),
        RepMove(_) => num(0.1, -1000.0, 1000.0),
        RepTurn(_) => num(1.0, -360.0, 360.0),
        RepSize(_) => num(0.01, 0.01, 10.0),
        ScatterMove => num(0.1, 0.0, 100.0),
        ScatterTurn | ScatterSize => num(0.01, 0.0, 1.0),
        ScatterSeed => num(1.0, 0.0, 9999.0),
        _ => return None,
    })
}

/// The hour (R58) whose sun stands at `sky`'s elevation: the morning one
/// while its azimuth is under 180°, else the evening one; with the sun at
/// or under the horizon, the hour its azimuth stands for.
fn hour_of_sun(sky: &crate::scene::Sky) -> f32 {
    let az = sky.sun_azimuth.rem_euclid(360.0);
    if sky.sun_elevation <= 0.0 {
        return az / 15.0;
    }
    // Inverts Sky::set_time's elevation = 60·sin(π(t − 6)/12).
    let k = 12.0 * (sky.sun_elevation / 60.0).min(1.0).asin() / std::f32::consts::PI;
    if az < 180.0 { 6.0 + k } else { 18.0 - k }
}

impl Editor {
    /// What a number row shows now; `None` when it has nothing to show
    /// (no scene, or no selected object of the right kind).
    pub fn number(&self, c: Control) -> Option<f32> {
        use Control::*;
        let n = spec(c)?;
        let s = self.scene.as_ref()?;
        let o = || self.selected.and_then(|id| s.get(id));
        let m = || self.edited_material();
        let l = || match &o()?.kind {
            ObjectKind::Light(l) => Some(l),
            _ => None,
        };
        let t = || match &o()?.kind {
            ObjectKind::Text(t) => Some(t),
            _ => None,
        };
        let ter = || self.selected_terrain().map(|(_, t)| t);
        let v = match c {
            PosX => o()?.at.pos.x,
            PosY => o()?.at.pos.y,
            PosZ => o()?.at.pos.z,
            TurnX => o()?.at.turn.x,
            TurnY => o()?.at.turn.y,
            TurnZ => o()?.at.turn.z,
            SizeX => o()?.at.size.x,
            SizeY => o()?.at.size.y,
            SizeZ => o()?.at.size.z,
            Fov => s.camera.fov,
            SunAz => s.sky.sun_azimuth,
            SunEl => s.sky.sun_elevation,
            SunStrength => s.sky.sun_strength,
            Haze => s.sky.haze,
            Fog => s.sky.fog,
            FogHeight => s.sky.fog_height,
            CloudCover => s.sky.cloud_cover,
            CloudHeight => s.sky.cloud_height,
            Ambient => s.sky.ambient,
            TimeOfDay => s.sky.time.unwrap_or_else(|| hour_of_sun(&s.sky)),
            SunGlow => s.sky.glow,
            MoonPhase => s.sky.moon_phase,
            StarDensity => s.sky.star_density,
            CloudThickness => s.sky.cloud_thickness,
            CloudDensity => s.sky.cloud_density,
            CloudScale => s.sky.cloud_scale,
            RainbowStrength => s.sky.rainbow_strength,
            Gloss => m()?.gloss,
            Shine => m()?.shine,
            Mirror => m()?.mirror,
            Clear => m()?.clear,
            Bend => m()?.bend,
            Bump => m()?.bump,
            PatternScale => m()?.pattern_scale,
            RenderW => s.render_size.0 as f32,
            RenderH => s.render_size.1 as f32,
            LightStrength => l()?.strength,
            LightRange => l()?.range,
            LightCone | LightSoftness => match l()?.shape {
                LampShape::Spot { cone, softness } | LampShape::Square { cone, softness } => {
                    if c == LightCone { cone } else { softness }
                }
                _ => return None,
            },
            LightWidth | LightHeight => match l()?.shape {
                LampShape::Area { width, height } => {
                    if c == LightWidth {
                        width
                    } else {
                        height
                    }
                }
                _ => return None,
            },
            // An area light is always soft (R55).
            ShadowSoftness => match l()? {
                l if matches!(l.shape, LampShape::Area { .. }) => return None,
                l => l.shadow_softness,
            },
            GelScale => l()?.gel.as_ref()?.scale,
            ReflectionBlur => m()?.blur,
            // Not where Picture… and Layers… are hidden (M2).
            TextureScale if self.picture_editable() => m()?.texture.as_ref()?.scale,
            LayerAmount(i) if self.layers_editable() => m()?.layers.get(i)?.amount,
            LayerScale(i) if self.layers_editable() => m()?.layers.get(i)?.scale,
            VolumeDensity => m()?.volume.as_ref()?.density,
            Patchiness => m()?.volume.as_ref()?.patchiness,
            SunSize => s.effects.sun_size,
            Aperture => s.effects.aperture,
            Focus => s.effects.focus,
            SkyLightAmount => s.effects.sky_light_amount,
            TorusMinor => match o()?.kind {
                ObjectKind::Shape(Shape::Torus { minor }) => minor,
                _ => return None,
            },
            BlobStrength => match o()?.kind {
                ObjectKind::Shape(Shape::Blob { strength }) => strength,
                _ => return None,
            },
            RockSeed | RockRoughness | RockSharpness => match &o()?.kind {
                ObjectKind::Rock(r) => match c {
                    RockSeed => r.seed as f32,
                    RockRoughness => r.roughness,
                    _ => r.sharpness,
                },
                _ => return None,
            },
            TreeSeed | TreeHeight | TreeTrunk | TreeBranches | TreeLeafSize | TreeLeafDensity => {
                match &o()?.kind {
                    ObjectKind::Tree(t) => match c {
                        TreeSeed => t.seed as f32,
                        TreeHeight => t.height,
                        TreeTrunk => t.trunk,
                        TreeBranches => t.branches as f32,
                        TreeLeafSize => t.leaf_size,
                        _ => t.leaf_density,
                    },
                    _ => return None,
                }
            }
            Depth => solid(&o()?.kind)?.0,
            BevelSize(Side::Front) => solid(&o()?.kind)?.1.size,
            BevelSize(Side::Back) => solid(&o()?.kind)?.2.size,
            LetterSpacing => t()?.spacing,
            LineSpacing => t()?.line_spacing,
            BrushSize => ter()?.brush_size,
            BrushStrength => ter()?.strength,
            Roughness => ter()?.roughness,
            Seed => ter()?.seed as f32,
            ErosionAmount => ter()?.erosion,
            CliffSlope => ter()?.look.cliff_slope,
            SnowLine => ter()?.look.snow_line,
            Copies | RepMove(_) | RepTurn(_) | RepSize(_) | ScatterMove | ScatterTurn
            | ScatterSize | ScatterSeed => self.setting(c)?,
            _ => return None,
        };
        Some(v * n.scale)
    }

    /// Write `v` (shown units, held to the row's range) into the scene,
    /// with no undo step.
    pub(super) fn put(&mut self, c: Control, v: f32) {
        use Control::*;
        let (Some(n), true) = (spec(c), v.is_finite()) else {
            return;
        };
        let v = if c == SunAz {
            v.rem_euclid(360.0)
        } else {
            v.clamp(n.lo, n.hi)
        } / n.scale;
        if self.put_setting(c, v) {
            return;
        }
        let (sel, band) = (self.selected, self.material_for);
        let Some(s) = &mut self.scene else { return };
        match c {
            Fov => {
                s.camera.fov = v;
                if self.look_through {
                    self.view.fov = v;
                }
            }
            // Placing the sun by hand lets go of the time of day.
            SunAz => (s.sky.sun_azimuth, s.sky.time) = (v, None),
            SunEl => (s.sky.sun_elevation, s.sky.time) = (v, None),
            TimeOfDay => s.sky.set_time(v),
            SunGlow => s.sky.glow = v,
            MoonPhase => s.sky.moon_phase = v,
            StarDensity => s.sky.star_density = v,
            CloudThickness => s.sky.cloud_thickness = v,
            CloudDensity => s.sky.cloud_density = v,
            CloudScale => s.sky.cloud_scale = v,
            RainbowStrength => s.sky.rainbow_strength = v,
            SunStrength => s.sky.sun_strength = v,
            Haze => s.sky.haze = v,
            Fog => s.sky.fog = v,
            FogHeight => s.sky.fog_height = v,
            CloudCover => s.sky.cloud_cover = v,
            CloudHeight => s.sky.cloud_height = v,
            Ambient => s.sky.ambient = v,
            SunSize => s.effects.sun_size = v,
            Aperture => s.effects.aperture = v,
            Focus => s.effects.focus = v,
            SkyLightAmount => s.effects.sky_light_amount = v,
            RenderW => s.render_size.0 = v.round() as u32,
            RenderH => s.render_size.1 = v.round() as u32,
            _ => {
                let Some(o) = sel.and_then(|id| s.get_mut(id)) else {
                    return;
                };
                let mut size = o.at.size;
                match c {
                    PosX => o.at.pos.x = v,
                    PosY => o.at.pos.y = v,
                    PosZ => o.at.pos.z = v,
                    TurnX => o.at.turn.x = v,
                    TurnY => o.at.turn.y = v,
                    TurnZ => o.at.turn.z = v,
                    SizeX | SizeY | SizeZ => {
                        let i = match c {
                            SizeX => 0,
                            SizeY => 1,
                            _ => 2,
                        };
                        size[i] = v;
                        o.at.set_size(size);
                    }
                    LightStrength | LightRange | LightCone | LightSoftness | LightWidth
                    | LightHeight | ShadowSoftness | GelScale => {
                        if let ObjectKind::Light(l) = &mut o.kind {
                            match (c, &mut l.shape) {
                                (LightStrength, _) => l.strength = v,
                                (LightRange, _) => l.range = v,
                                (ShadowSoftness, _) => l.shadow_softness = v,
                                (GelScale, _) => {
                                    if let Some(g) = &mut l.gel {
                                        g.scale = v;
                                    }
                                }
                                (
                                    LightCone,
                                    LampShape::Spot { cone, .. } | LampShape::Square { cone, .. },
                                ) => *cone = v,
                                (
                                    LightSoftness,
                                    LampShape::Spot { softness, .. }
                                    | LampShape::Square { softness, .. },
                                ) => *softness = v,
                                (LightWidth, LampShape::Area { width, .. }) => *width = v,
                                (LightHeight, LampShape::Area { height, .. }) => *height = v,
                                _ => {}
                            }
                        }
                    }
                    TorusMinor => {
                        if let ObjectKind::Shape(Shape::Torus { minor }) = &mut o.kind {
                            *minor = v;
                        }
                    }
                    BlobStrength => {
                        if let ObjectKind::Shape(Shape::Blob { strength }) = &mut o.kind {
                            *strength = v;
                        }
                    }
                    RockSeed | RockRoughness | RockSharpness => {
                        if let ObjectKind::Rock(r) = &mut o.kind {
                            match c {
                                RockSeed => r.seed = v.round() as u32,
                                RockRoughness => r.roughness = v,
                                _ => r.sharpness = v,
                            }
                        }
                    }
                    TreeSeed | TreeHeight | TreeTrunk | TreeBranches | TreeLeafSize
                    | TreeLeafDensity => {
                        if let ObjectKind::Tree(t) = &mut o.kind {
                            match c {
                                TreeSeed => t.seed = v.round() as u32,
                                TreeHeight => t.height = v,
                                TreeTrunk => t.trunk = v,
                                TreeBranches => t.branches = v.round() as u32,
                                TreeLeafSize => t.leaf_size = v,
                                _ => t.leaf_density = v,
                            }
                        }
                    }
                    Depth | BevelSize(_) => {
                        if let Some((d, front, back)) = solid_mut(&mut o.kind) {
                            match c {
                                Depth => *d = v,
                                BevelSize(Side::Front) => front.size = v,
                                _ => back.size = v,
                            }
                        }
                    }
                    LetterSpacing | LineSpacing => {
                        if let ObjectKind::Text(t) = &mut o.kind {
                            if c == LetterSpacing {
                                t.spacing = v;
                            } else {
                                t.line_spacing = v;
                            }
                        }
                    }
                    BrushSize | BrushStrength | Roughness | Seed | ErosionAmount | CliffSlope
                    | SnowLine => {
                        if let ObjectKind::Terrain(t) = &mut o.kind {
                            match c {
                                BrushSize => t.brush_size = v,
                                BrushStrength => t.strength = v,
                                Roughness => t.roughness = v,
                                Seed => t.seed = v.round() as u32,
                                ErosionAmount => t.erosion = v,
                                CliffSlope => t.look.cliff_slope = v,
                                _ => t.look.snow_line = v,
                            }
                        }
                    }
                    _ => {
                        let Some(m) = band_mut(o, band) else { return };
                        match c {
                            Gloss => m.gloss = v,
                            Shine => m.shine = v,
                            Mirror => m.mirror = v,
                            ReflectionBlur => m.blur = v,
                            TextureScale => {
                                if let Some(t) = &mut m.texture {
                                    t.scale = v;
                                }
                            }
                            LayerAmount(i) | LayerScale(i) => {
                                if let Some(l) = m.layers.get_mut(i) {
                                    if c == LayerAmount(i) {
                                        l.amount = v;
                                    } else {
                                        l.scale = v;
                                    }
                                }
                            }
                            VolumeDensity | Patchiness => {
                                if let Some(vol) = &mut m.volume {
                                    if c == VolumeDensity {
                                        vol.density = v;
                                    } else {
                                        vol.patchiness = v;
                                    }
                                }
                            }
                            Clear => m.clear = v,
                            Bend => m.bend = v,
                            Bump => m.bump = v,
                            PatternScale => m.pattern_scale = v,
                            _ => {}
                        }
                    }
                }
            }
        }
    }

    /// Nudge a number by `steps` of its step (scroll notches or drag), with
    /// no undo step.
    pub(super) fn nudge(&mut self, c: Control, steps: f32) {
        let (Some(now), Some(n)) = (self.number(c), spec(c)) else {
            return;
        };
        self.put(c, now + steps * n.step);
        // A scene tool's setting isn't the scene's.
        if self.number(c) != Some(now) && self.setting(c).is_none() {
            self.dirty();
        }
    }

    /// Set a number row to exactly `v` (in the units it shows), as one undo
    /// step. A render size over the cap is refused with a note.
    pub fn set_number(&mut self, c: Control, v: f32) {
        if !v.is_finite() || self.number(c).is_none() {
            return;
        }
        if matches!(c, Control::RenderW | Control::RenderH) && v > MAX_RENDER as f32 {
            self.say(TOO_BIG);
            return;
        }
        let Some(before) = self.scene.clone() else {
            return;
        };
        self.put(c, v);
        self.commit(before);
    }

    /// Finish typing a number in: the value is used if it reads as one.
    pub(super) fn finish_entering(&mut self) {
        if let Some((c, text)) = self.entering.take()
            && let Ok(v) = text.trim().parse::<f32>()
        {
            self.set_number(c, v);
        }
    }
}
