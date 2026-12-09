//! GPU-composited `Windows.UI.Composition` animation builders, origin-anchored morph math,
//! and dual-interface COM delegates (`IInspectable` + `IPointerEventHandler`, `LayoutUpdated`)
//! for Apple-style Start Menu folder open/close morphing (60–165 Hz in DWM, 0% idle CPU).

use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use windows::Foundation::TimeSpan;
use windows::UI::Composition::{
    AnimationDelayBehavior, AnimationIterationBehavior, AnimationStopBehavior,
    CompositionAnimationGroup, CompositionClip, CompositionEasingFunction, Compositor, Visual,
};
use windows::core::{GUID, HRESULT, HSTRING, Interface};
use windows_numerics::{Vector2, Vector3};

use crate::xaml_om::{
    ComPtr, IID_IAGILEOBJECT, IID_IDEPENDENCYPROPERTYCHANGEDCALLBACK,
    IID_IEVENTHANDLER_INSPECTABLE, IID_IINSPECTABLE, IID_IPOINTEREVENTHANDLER,
    IID_IREFERENCE_POINTEREVENTHANDLER, IID_IUNKNOWN, IInspectableVtbl, IReferenceDelegateVtbl,
    IUnknownVtbl, WinRtDelegateVtbl,
};

const S_OK: HRESULT = HRESULT(0);
const E_NOINTERFACE: HRESULT = HRESULT(-2147467262_i32); // 0x80004002
const E_POINTER: HRESULT = HRESULT(-2147467261_i32); // 0x80004003

/// 2D rectangle in `PageRoot`-local DIP coordinates.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct RectF {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl RectF {
    pub fn cx(self) -> f64 {
        self.x + self.w * 0.5
    }

    pub fn cy(self) -> f64 {
        self.y + self.h * 0.5
    }

    pub fn contains_padded(self, px: f64, py: f64, pad: f64) -> bool {
        px >= self.x - pad
            && px <= self.x + self.w + pad
            && py >= self.y - pad
            && py <= self.y + self.h + pad
    }

    pub fn to_array(self) -> [f64; 4] {
        [self.x, self.y, self.w, self.h]
    }
}

/// Exact origin-anchored transform parameters mapping an open folder canvas `(target)` back onto
/// the clicked folder tile `(origin)` in `PageRoot` / `StartFolderModal` coordinate space.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MorphTransform {
    /// CenterPoint X inside `StartFolderModal` (`target.cx()`).
    pub center_x: f32,
    /// CenterPoint Y inside `StartFolderModal` (`target.cy()`).
    pub center_y: f32,
    /// Initial/final horizontal offset `origin.cx() - target.cx()`.
    pub dx: f32,
    /// Initial/final vertical offset `origin.cy() - target.cy()`.
    pub dy: f32,
    /// Initial/final uniform scale ratio matching origin icon card size relative to target canvas.
    pub s0: f32,
}

/// Computes exact origin-anchored morph parameters from `origin` tile rect to `target` canvas rect
/// when animating `StartFolderModal` directly (`PageRoot`-space `CenterPoint`).
pub fn compute_origin_morph(origin: RectF, target: RectF) -> MorphTransform {
    let tw = target.w.max(120.0);
    let th = target.h.max(120.0);
    let ow = origin.w.clamp(44.0, 260.0);
    let oh = origin.h.clamp(44.0, 260.0);
    let ratio_x = ow / tw;
    let ratio_y = oh / th;
    // Blend horizontal and vertical fit ratios, clamped to `[0.22, 0.50]` so icons stay crisp.
    let s0 = (ratio_x * 0.65 + ratio_y * 0.35).clamp(0.22, 0.50);
    let tcx = target.x + tw * 0.5;
    let tcy = target.y + th * 0.5;
    let dx = (origin.cx() - tcx).clamp(-900.0, 900.0);
    let dy = (origin.cy() - tcy).clamp(-900.0, 900.0);
    MorphTransform {
        center_x: tcx as f32,
        center_y: tcy as f32,
        dx: dx as f32,
        dy: dy as f32,
        s0: s0 as f32,
    }
}

/// Computes exact origin-anchored morph parameters when animating `ContentControl` inside a
/// stationary, GPU-clipped `StartFolderModal` (`ContentControl`-local `CenterPoint` at `(w/2, h/2)`,
/// with `(dx, dy)` still mapping `target.center` exactly onto `origin.center` in `PageRoot` space).
pub fn compute_content_origin_morph(origin: RectF, target: RectF) -> MorphTransform {
    let mut tf = compute_origin_morph(origin, target);
    tf.center_x = (target.w.max(120.0) * 0.5) as f32;
    tf.center_y = (target.h.max(120.0) * 0.5) as f32;
    tf
}

/// Installs a stationary GPU `CompositionGeometricClip` (`CompositionRoundedRectangleGeometry`) on
/// `StartFolderModal`'s `Visual`, confining all expanding/collapsing folder icons and titles strictly
/// inside the main Start Menu glass area (`y = -search_h .. page_h - 8px`), so nothing can EVER
/// bleed over the bottom footer (`MOHAMMAD RABIE`, Places, Power) or outside rounded outer corners!
pub fn apply_folder_canvas_clip(
    modal_visual: &Visual,
    compositor: &Compositor,
    page_w: f64,
    page_h: f64,
    search_h: f64,
    corner_radius: f32,
) -> Result<(), String> {
    let geom = compositor
        .CreateRoundedRectangleGeometry()
        .map_err(|e| format!("CreateRoundedRectangleGeometry: {e}"))?;
    let clip_top = -search_h.clamp(0.0, 96.0);
    let clip_bottom = (page_h - 8.0).max(120.0);
    let clip_w = page_w.max(120.0);
    let clip_h = (clip_bottom - clip_top).max(120.0);
    geom.SetOffset(Vector2 {
        X: 0.0,
        Y: clip_top as f32,
    })
    .map_err(|e| format!("clip SetOffset: {e}"))?;
    geom.SetSize(Vector2 {
        X: clip_w as f32,
        Y: clip_h as f32,
    })
    .map_err(|e| format!("clip SetSize: {e}"))?;
    geom.SetCornerRadius(Vector2 {
        X: corner_radius.clamp(0.0, 28.0),
        Y: corner_radius.clamp(0.0, 28.0),
    })
    .map_err(|e| format!("clip SetCornerRadius: {e}"))?;
    let clip = compositor
        .CreateGeometricClipWithGeometry(&geom)
        .map_err(|e| format!("CreateGeometricClipWithGeometry: {e}"))?;
    modal_visual
        .SetClip(&clip)
        .map_err(|e| format!("Visual::SetClip: {e}"))?;
    Ok(())
}

/// Clears any GPU `CompositionClip` installed on `visual` (`100%` lossless revert).
pub fn clear_visual_clip(visual: &Visual) {
    let _ = visual.SetClip(None::<&CompositionClip>);
}

pub fn timespan_ms(ms: u32) -> TimeSpan {
    TimeSpan {
        Duration: i64::from(ms) * 10_000,
    }
}

/// Evaluates a normalized damped harmonic spring response over `u in [0.0, 1.0]`
/// (`0.0` at start, `1.0` at end; `zeta = 0.90` delivers crisp Apple-like fluid settle).
pub fn spring_progress(u: f64, damping_ratio: f64) -> f64 {
    if u <= 0.0 {
        return 0.0;
    }
    if u >= 1.0 {
        return 1.0;
    }
    let z = damping_ratio.clamp(0.65, 1.0);
    // Natural angular frequency chosen so `e^(-z * omega) <= 0.0025` at `u = 1.0`.
    let omega = 6.6 / z;
    let eval = |t: f64| -> f64 {
        if z < 0.995 {
            let s = (1.0 - z * z).sqrt();
            let wd = omega * s;
            let decay = (-z * omega * t).exp();
            1.0 - decay * ((wd * t).cos() + (z / s) * (wd * t).sin())
        } else {
            let decay = (-omega * t).exp();
            1.0 - decay * (1.0 + omega * t)
        }
    };
    let raw = eval(u);
    let end_raw = eval(1.0);
    raw + (1.0 - end_raw) * u * u
}

fn make_bezier(compositor: &Compositor, x1: f32, y1: f32, x2: f32, y2: f32) -> Result<CompositionEasingFunction, String> {
    compositor
        .CreateCubicBezierEasingFunction(Vector2 { X: x1, Y: y1 }, Vector2 { X: x2, Y: y2 })
        .map_err(|e| format!("CreateCubicBezierEasingFunction: {e}"))?
        .cast()
        .map_err(|e| format!("cast easing: {e}"))
}

/// Starts the origin-anchored full-canvas spring expansion directly on `ContentControl`'s `Visual`
/// (clipped strictly above the bottom footer by `StartFolderModal`'s stationary GPU clip).
pub fn start_folder_open_morph(
    visual: &Visual,
    compositor: &Compositor,
    tf: MorphTransform,
    open_ms: u32,
    damping_ratio: f64,
) -> Result<(), String> {
    let dur_ms = open_ms.clamp(180, 420);
    let fade_ms = (dur_ms * 46 / 100).clamp(105, 145);
    let zeta = damping_ratio.clamp(0.88, 1.0);
    let _ = visual.StopAnimation(&HSTRING::from("CenterPoint"));
    let _ = visual.SetCenterPoint(Vector3 {
        X: tf.center_x,
        Y: tf.center_y,
        Z: 0.0,
    });

    // 12-knot analytical critically-damped spring curve evaluated directly by DWM at 60–165 Hz!
    const KNOTS: [f32; 12] = [
        0.0, 0.06, 0.13, 0.21, 0.30, 0.40, 0.51, 0.62, 0.73, 0.83, 0.92, 1.0,
    ];
    let scale_anim = compositor
        .CreateVector3KeyFrameAnimation()
        .map_err(|e| format!("open scale anim: {e}"))?;
    scale_anim
        .SetDuration(timespan_ms(dur_ms))
        .map_err(|e| format!("open scale dur: {e}"))?;
    let _ = scale_anim.SetStopBehavior(AnimationStopBehavior::SetToFinalValue);

    let trans_anim = compositor
        .CreateVector3KeyFrameAnimation()
        .map_err(|e| format!("open trans anim: {e}"))?;
    trans_anim
        .SetDuration(timespan_ms(dur_ms))
        .map_err(|e| format!("open trans dur: {e}"))?;
    let _ = trans_anim.SetStopBehavior(AnimationStopBehavior::SetToFinalValue);

    let s0 = f64::from(tf.s0);
    let dx = f64::from(tf.dx);
    let dy = f64::from(tf.dy);
    for &k in &KNOTS {
        let p = spring_progress(f64::from(k), zeta);
        let s = (s0 + (1.0 - s0) * p) as f32;
        let tx = (dx * (1.0 - p)) as f32;
        let ty = (dy * (1.0 - p)) as f32;
        scale_anim
            .InsertKeyFrame(k, Vector3 { X: s, Y: s, Z: 1.0 })
            .map_err(|e| format!("open scale k={k}: {e}"))?;
        trans_anim
            .InsertKeyFrame(k, Vector3 { X: tx, Y: ty, Z: 0.0 })
            .map_err(|e| format!("open trans k={k}: {e}"))?;
    }

    let ease_fade = make_bezier(compositor, 0.16, 1.0, 0.30, 1.0)?;
    let fade_anim = compositor
        .CreateScalarKeyFrameAnimation()
        .map_err(|e| format!("open fade anim: {e}"))?;
    fade_anim
        .InsertKeyFrame(0.0, 0.0)
        .map_err(|e| format!("open fade k0: {e}"))?;
    fade_anim
        .InsertKeyFrame(0.42, 0.58)
        .map_err(|e| format!("open fade kmid: {e}"))?;
    fade_anim
        .InsertKeyFrameWithEasingFunction(1.0, 1.0, &ease_fade)
        .map_err(|e| format!("open fade k1: {e}"))?;
    fade_anim
        .SetDuration(timespan_ms(fade_ms))
        .map_err(|e| format!("open fade dur: {e}"))?;
    let _ = fade_anim.SetDelayTime(timespan_ms(14));
    let _ = fade_anim.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay);
    let _ = fade_anim.SetIterationBehavior(AnimationIterationBehavior::Count);
    let _ = fade_anim.SetStopBehavior(AnimationStopBehavior::SetToFinalValue);

    // Lock safe visible static base properties BEFORE starting the keyframe animations (`SetInitialValueBeforeDelay`
    // holds `0.0` during the 14ms head-start while `SetToFinalValue` guarantees the open folder can NEVER
    // strand invisible if stopped or suspended!).
    let _ = visual.SetScale(Vector3 { X: 1.0, Y: 1.0, Z: 1.0 });
    let _ = visual.SetOpacity(1.0);
    if let Ok(props) = visual.Properties() {
        let _ = props.InsertVector3(
            &HSTRING::from("Translation"),
            Vector3 { X: 0.0, Y: 0.0, Z: 0.0 },
        );
    }

    visual
        .StartAnimation(&HSTRING::from("Scale"), &scale_anim)
        .map_err(|e| format!("StartAnimation(Scale): {e}"))?;
    visual
        .StartAnimation(&HSTRING::from("Translation"), &trans_anim)
        .map_err(|e| format!("StartAnimation(Translation): {e}"))?;
    visual
        .StartAnimation(&HSTRING::from("Opacity"), &fade_anim)
        .map_err(|e| format!("StartAnimation(Opacity): {e}"))?;
    Ok(())
}

/// Returns the fast early-dissolve duration (`90..=112ms`) for closing an open folder canvas so
/// the wide 6-column icon grid becomes completely transparent BEFORE scaling down onto the `156×156`
/// category card or overlapping neighboring tiles and the returning `TopLevelRoot` grid.
pub fn folder_close_fade_ms(close_ms: u32) -> u32 {
    (close_ms.clamp(170, 360) * 41 / 100).clamp(90, 112)
}

/// Computes the gentle proportional directional close target `(end_dx, end_dy, end_scale)` for
/// `ContentControl`: pulls smoothly ~36% toward the parent tile while keeping scale `>= 0.68` so
/// the eye reads cohesive return motion WITHOUT crushing 18–28 icons & text into tiny opaque clutter
/// colliding over or spilling past the `156×156` category card!
pub fn compute_close_recede_target(tf: MorphTransform) -> (f32, f32, f32) {
    let end_dx = (tf.dx * 0.36).clamp(-220.0, 220.0);
    let end_dy = (tf.dy * 0.36).clamp(-180.0, 180.0);
    (end_dx, end_dy, 0.68)
}

/// Builds the crisp Apple Launchpad-style reverse-dissolve `CompositionAnimationGroup`: pulls the
/// open folder proportionally toward its parent tile `(end_dx, end_dy, 0.68)` while dissolving to
/// `Opacity = 0.0` within `~104ms` — zero shrunken full-grid ghost spilling onto neighboring cards!
pub fn build_folder_reverse_hide_group(
    compositor: &Compositor,
    tf: MorphTransform,
    close_ms: u32,
) -> Result<CompositionAnimationGroup, String> {
    let dur_ms = close_ms.clamp(170, 360);
    let glide_ms = (dur_ms * 64 / 100).clamp(135, 175);
    let fade_ms = folder_close_fade_ms(dur_ms);
    let (end_dx, end_dy, end_scale) = compute_close_recede_target(tf);
    let ease_glide = make_bezier(compositor, 0.36, 0.0, 0.62, 1.0)?;
    let ease_fade = make_bezier(compositor, 0.40, 0.0, 0.22, 1.0)?;

    let group = compositor
        .CreateAnimationGroup()
        .map_err(|e| format!("CreateAnimationGroup(reverse hide): {e}"))?;

    let scale = compositor
        .CreateVector3KeyFrameAnimation()
        .map_err(|e| format!("hide scale: {e}"))?;
    scale.SetTarget(&HSTRING::from("Scale")).map_err(|e| format!("hide scale target: {e}"))?;
    scale
        .InsertExpressionKeyFrame(0.0, &HSTRING::from("this.StartingValue"))
        .map_err(|e| format!("hide scale k0: {e}"))?;
    scale
        .InsertKeyFrameWithEasingFunction(
            1.0,
            Vector3 {
                X: end_scale,
                Y: end_scale,
                Z: 1.0,
            },
            &ease_glide,
        )
        .map_err(|e| format!("hide scale k1: {e}"))?;
    scale
        .SetDuration(timespan_ms(glide_ms))
        .map_err(|e| format!("hide scale dur: {e}"))?;
    let _ = scale.SetStopBehavior(AnimationStopBehavior::SetToFinalValue);
    group.Add(&scale).map_err(|e| format!("group.Add(scale): {e}"))?;

    let trans = compositor
        .CreateVector3KeyFrameAnimation()
        .map_err(|e| format!("hide trans: {e}"))?;
    trans
        .SetTarget(&HSTRING::from("Translation"))
        .map_err(|e| format!("hide trans target: {e}"))?;
    trans
        .InsertExpressionKeyFrame(0.0, &HSTRING::from("this.StartingValue"))
        .map_err(|e| format!("hide trans k0: {e}"))?;
    trans
        .InsertKeyFrameWithEasingFunction(
            1.0,
            Vector3 {
                X: end_dx,
                Y: end_dy,
                Z: 0.0,
            },
            &ease_glide,
        )
        .map_err(|e| format!("hide trans k1: {e}"))?;
    trans
        .SetDuration(timespan_ms(glide_ms))
        .map_err(|e| format!("hide trans dur: {e}"))?;
    let _ = trans.SetStopBehavior(AnimationStopBehavior::SetToFinalValue);
    group.Add(&trans).map_err(|e| format!("group.Add(trans): {e}"))?;

    // Dissolve the full-width icon grid rapidly (`0.0 -> 0.42 @ 45% -> 0.0 @ 100%` over `~104ms`)
    // so it disappears completely BEFORE `TopLevelRoot` returns past ~30% opacity and long before
    // reaching the `156×156` category card or neighboring cards!
    let fade = compositor
        .CreateScalarKeyFrameAnimation()
        .map_err(|e| format!("hide fade: {e}"))?;
    fade.SetTarget(&HSTRING::from("Opacity")).map_err(|e| format!("hide fade target: {e}"))?;
    fade.InsertExpressionKeyFrame(0.0, &HSTRING::from("this.StartingValue"))
        .map_err(|e| format!("hide fade k0: {e}"))?;
    fade.InsertKeyFrame(0.45, 0.42)
        .map_err(|e| format!("hide fade k_mid: {e}"))?;
    fade.InsertKeyFrameWithEasingFunction(1.0, 0.0, &ease_fade)
        .map_err(|e| format!("hide fade k1: {e}"))?;
    fade.SetDuration(timespan_ms(fade_ms))
        .map_err(|e| format!("hide fade dur: {e}"))?;
    let _ = fade.SetStopBehavior(AnimationStopBehavior::SetToFinalValue);
    group.Add(&fade).map_err(|e| format!("group.Add(fade): {e}"))?;

    Ok(group)
}

/// Rapidly dissolves `FolderLabels` (`Productivity` / `← Subfolder` header) in `~60ms` on close
/// so the header vanishes cleanly near the top before anything can approach the `"All"` label.
pub fn start_title_close_fade(visual: &Visual, compositor: &Compositor, dur_ms: u32) {
    let d = dur_ms.clamp(45, 75);
    let Ok(ease) = make_bezier(compositor, 0.40, 0.0, 0.25, 1.0) else {
        return;
    };
    if let Ok(fade) = compositor.CreateScalarKeyFrameAnimation() {
        let _ = fade.InsertExpressionKeyFrame(0.0, &HSTRING::from("this.StartingValue"));
        let _ = fade.InsertKeyFrameWithEasingFunction(1.0, 0.0, &ease);
        let _ = fade.SetDuration(timespan_ms(d));
        let _ = fade.SetStopBehavior(AnimationStopBehavior::SetToFinalValue);
        let _ = visual.StartAnimation(&HSTRING::from("Opacity"), &fade);
    }
    if let Ok(trans) = compositor.CreateVector3KeyFrameAnimation() {
        let _ = trans.InsertExpressionKeyFrame(0.0, &HSTRING::from("this.StartingValue"));
        let _ = trans.InsertKeyFrameWithEasingFunction(
            1.0,
            Vector3 { X: 0.0, Y: 4.0, Z: 0.0 },
            &ease,
        );
        let _ = trans.SetDuration(timespan_ms(d));
        let _ = trans.SetStopBehavior(AnimationStopBehavior::SetToFinalValue);
        let _ = visual.StartAnimation(&HSTRING::from("Translation"), &trans);
    }
}

/// Starts the exact reverse-morph immediately on `visual` (used when `IsHitTestVisible` flips off
/// before `Visibility` collapses, handing off seamlessly to `SetImplicitHideAnimation`).
pub fn start_folder_reverse_close_now(
    visual: &Visual,
    compositor: &Compositor,
    tf: MorphTransform,
    close_ms: u32,
) -> Result<(), String> {
    let _ = visual.SetCenterPoint(Vector3 {
        X: tf.center_x,
        Y: tf.center_y,
        Z: 0.0,
    });
    let group = build_folder_reverse_hide_group(compositor, tf, close_ms)?;
    visual
        .StartAnimationGroup(&group)
        .map_err(|e| format!("StartAnimationGroup(close): {e}"))
}

/// Builds a hold-visible `ImplicitHideAnimation` for nested `Grid#Root` / `UniversalTileContainer`
/// so DWM keeps their rendered folder icons alive at `Opacity = 1.0` for the full duration of
/// `StartFolderModal`'s reverse morph back into the parent tile (never capturing a stale `0.0`).
pub fn build_hold_visible_hide_group(
    compositor: &Compositor,
    hold_ms: u32,
) -> Result<CompositionAnimationGroup, String> {
    let group = compositor
        .CreateAnimationGroup()
        .map_err(|e| format!("CreateAnimationGroup(hold): {e}"))?;
    let hold = compositor
        .CreateScalarKeyFrameAnimation()
        .map_err(|e| format!("hold anim: {e}"))?;
    hold.SetTarget(&HSTRING::from("Opacity")).map_err(|e| format!("hold target: {e}"))?;
    hold.InsertKeyFrame(0.0, 1.0)
        .map_err(|e| format!("hold k0: {e}"))?;
    hold.InsertKeyFrame(1.0, 1.0)
        .map_err(|e| format!("hold k1: {e}"))?;
    hold.SetDuration(timespan_ms(hold_ms.clamp(110, 420)))
        .map_err(|e| format!("hold dur: {e}"))?;
    let _ = hold.SetStopBehavior(AnimationStopBehavior::SetToFinalValue);
    group.Add(&hold).map_err(|e| format!("group.Add(hold): {e}"))?;
    Ok(group)
}

/// Builds a paired `ImplicitShowAnimation` safety group guaranteeing DWM ALWAYS restores
/// `Opacity = 1.0`, `Scale = (1, 1, 1)`, and `Translation = (0, 0, 0)` whenever an element flips
/// `Collapsed -> Visible`, preventing a previous `ImplicitHideAnimation` from ever stranding it blank!
pub fn build_folder_show_safety_group(
    compositor: &Compositor,
    include_translation: bool,
) -> Result<CompositionAnimationGroup, String> {
    let group = compositor
        .CreateAnimationGroup()
        .map_err(|e| format!("CreateAnimationGroup(show safety): {e}"))?;
    let op = compositor
        .CreateScalarKeyFrameAnimation()
        .map_err(|e| format!("show op: {e}"))?;
    op.SetTarget(&HSTRING::from("Opacity")).map_err(|e| format!("show op target: {e}"))?;
    op.InsertKeyFrame(1.0, 1.0).map_err(|e| format!("show op k1: {e}"))?;
    op.SetDuration(timespan_ms(16)).map_err(|e| format!("show op dur: {e}"))?;
    let _ = op.SetStopBehavior(AnimationStopBehavior::SetToFinalValue);
    group.Add(&op).map_err(|e| format!("group.Add(show op): {e}"))?;

    let sc = compositor
        .CreateVector3KeyFrameAnimation()
        .map_err(|e| format!("show scale: {e}"))?;
    sc.SetTarget(&HSTRING::from("Scale")).map_err(|e| format!("show scale target: {e}"))?;
    sc.InsertKeyFrame(1.0, Vector3 { X: 1.0, Y: 1.0, Z: 1.0 })
        .map_err(|e| format!("show scale k1: {e}"))?;
    sc.SetDuration(timespan_ms(16)).map_err(|e| format!("show scale dur: {e}"))?;
    let _ = sc.SetStopBehavior(AnimationStopBehavior::SetToFinalValue);
    group.Add(&sc).map_err(|e| format!("group.Add(show scale): {e}"))?;

    if include_translation {
        let tr = compositor
            .CreateVector3KeyFrameAnimation()
            .map_err(|e| format!("show trans: {e}"))?;
        tr.SetTarget(&HSTRING::from("Translation"))
            .map_err(|e| format!("show trans target: {e}"))?;
        tr.InsertKeyFrame(1.0, Vector3 { X: 0.0, Y: 0.0, Z: 0.0 })
            .map_err(|e| format!("show trans k1: {e}"))?;
        tr.SetDuration(timespan_ms(16)).map_err(|e| format!("show trans dur: {e}"))?;
        let _ = tr.SetStopBehavior(AnimationStopBehavior::SetToFinalValue);
        group.Add(&tr).map_err(|e| format!("group.Add(show trans): {e}"))?;
    }
    Ok(group)
}

/// Completely isolates a hidden folder depth layer (`LevelOneGridView`/`FolderNameTextBlock` while
/// in `LevelTwo`, or `LevelTwoGridView`/`SubFolderNameTextBlock`/`GoToLevelOneButton` while in
/// `LevelOne`).
///
/// Windows natively only slides `LevelOne` / `LevelTwo` by hardcoded `±448px` (its narrow default
/// width), leaving `328px` of the inactive layer bleeding across our full-width (`776px`) canvas.
/// Setting `Visual.Opacity = 0.0` + signed `shift_x` (`-` for left `LevelOne`, `+` for right
/// `LevelTwo`) hides the inactive layer instantaneously on the GPU with zero XAML layout dirtying!
pub fn apply_level_one_hide(visual: &Visual, shift_x: f32) {
    let _ = visual.StopAnimation(&HSTRING::from("Opacity"));
    let _ = visual.StopAnimation(&HSTRING::from("Translation"));
    let _ = visual.SetOpacity(0.0);
    if shift_x.abs() > 1.0
        && let Ok(props) = visual.Properties()
    {
        let _ = props.InsertVector3(
            &HSTRING::from("Translation"),
            Vector3 {
                X: shift_x,
                Y: 0.0,
                Z: 0.0,
            },
        );
    }
}

/// Smoothly reveals `LevelOneGridView` / `FolderNameTextBlock` when navigating back (`←`) from
/// a nested `LevelTwo` subfolder to `LevelOne` (committing visible base state + `SetToFinalValue`).
pub fn apply_level_one_show(visual: &Visual, compositor: &Compositor, dur_ms: u32) {
    let _ = visual.StopAnimation(&HSTRING::from("Opacity"));
    let _ = visual.StopAnimation(&HSTRING::from("Translation"));
    let _ = visual.SetOpacity(1.0);
    if let Ok(props) = visual.Properties() {
        let _ = props.InsertVector3(
            &HSTRING::from("Translation"),
            Vector3 { X: 0.0, Y: 0.0, Z: 0.0 },
        );
    }
    let Ok(ease) = make_bezier(compositor, 0.16, 1.0, 0.30, 1.0) else {
        return;
    };
    if let Ok(fade) = compositor.CreateScalarKeyFrameAnimation() {
        let _ = fade.InsertKeyFrame(0.0, 0.0);
        let _ = fade.InsertKeyFrameWithEasingFunction(1.0, 1.0, &ease);
        let _ = fade.SetDuration(timespan_ms(dur_ms.clamp(80, 180)));
        let _ = fade.SetStopBehavior(AnimationStopBehavior::SetToFinalValue);
        let _ = visual.StartAnimation(&HSTRING::from("Opacity"), &fade);
    }
}

/// Smoothly recedes a background surface (`TopLevelRoot` or Search Row) with crisp depth scale
/// & fast ease-out fade from `this.StartingValue` (zero single-frame snap even if interrupting a close!).
pub fn start_background_recede(
    visual: &Visual,
    compositor: &Compositor,
    center: Vector3,
    target_scale: f32,
    target_trans_y: f32,
    scale_ms: u32,
    fade_ms: u32,
) {
    let _ = visual.StopAnimation(&HSTRING::from("CenterPoint"));
    let _ = visual.SetCenterPoint(center);
    let Ok(ease_depth) = make_bezier(compositor, 0.22, 1.0, 0.36, 1.0) else {
        return;
    };
    let Ok(ease_fade) = make_bezier(compositor, 0.18, 0.90, 0.30, 1.0) else {
        return;
    };
    if let Ok(scale) = compositor.CreateVector3KeyFrameAnimation() {
        let _ = scale.InsertExpressionKeyFrame(0.0, &HSTRING::from("this.StartingValue"));
        let _ = scale.InsertKeyFrameWithEasingFunction(
            1.0,
            Vector3 {
                X: target_scale,
                Y: target_scale,
                Z: 1.0,
            },
            &ease_depth,
        );
        let _ = scale.SetDuration(timespan_ms(scale_ms));
        let _ = scale.SetStopBehavior(AnimationStopBehavior::SetToFinalValue);
        let _ = visual.StartAnimation(&HSTRING::from("Scale"), &scale);
    }
    if target_trans_y.abs() > 0.1
        && let Ok(trans) = compositor.CreateVector3KeyFrameAnimation()
    {
        let _ = trans.InsertExpressionKeyFrame(0.0, &HSTRING::from("this.StartingValue"));
        let _ = trans.InsertKeyFrameWithEasingFunction(
            1.0,
            Vector3 {
                X: 0.0,
                Y: target_trans_y,
                Z: 0.0,
            },
            &ease_depth,
        );
        let _ = trans.SetDuration(timespan_ms(scale_ms));
        let _ = trans.SetStopBehavior(AnimationStopBehavior::SetToFinalValue);
        let _ = visual.StartAnimation(&HSTRING::from("Translation"), &trans);
    }
    if let Ok(fade) = compositor.CreateScalarKeyFrameAnimation() {
        let _ = fade.InsertExpressionKeyFrame(0.0, &HSTRING::from("this.StartingValue"));
        let _ = fade.InsertKeyFrameWithEasingFunction(1.0, 0.0, &ease_fade);
        let _ = fade.SetDuration(timespan_ms(fade_ms));
        let _ = fade.SetStopBehavior(AnimationStopBehavior::SetToFinalValue);
        let _ = visual.StartAnimation(&HSTRING::from("Opacity"), &fade);
    }
}

/// Smoothly returns a receded background surface (`TopLevelRoot` or Search Row) to full scale & opacity
/// directly from its live GPU `this.StartingValue` with `SetToFinalValue` (never pre-setting static
/// `Opacity = 1.0` mid-batch, which could snap on interrupt, while guaranteeing `1.0` on stop/complete!).
#[allow(clippy::too_many_arguments)]
pub fn start_background_return(
    visual: &Visual,
    compositor: &Compositor,
    center: Vector3,
    animate_translation: bool,
    scale_ms: u32,
    scale_delay_ms: u32,
    fade_ms: u32,
    fade_delay_ms: u32,
) {
    let _ = visual.StopAnimation(&HSTRING::from("CenterPoint"));
    let _ = visual.SetCenterPoint(center);

    let Ok(ease_ret) = make_bezier(compositor, 0.20, 1.0, 0.34, 1.0) else {
        return;
    };
    if let Ok(scale) = compositor.CreateVector3KeyFrameAnimation() {
        let _ = scale.InsertExpressionKeyFrame(0.0, &HSTRING::from("this.StartingValue"));
        let _ = scale.InsertKeyFrameWithEasingFunction(
            1.0,
            Vector3 { X: 1.0, Y: 1.0, Z: 1.0 },
            &ease_ret,
        );
        let _ = scale.SetDuration(timespan_ms(scale_ms));
        if scale_delay_ms > 0 {
            let _ = scale.SetDelayTime(timespan_ms(scale_delay_ms));
            let _ = scale.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay);
        }
        let _ = scale.SetStopBehavior(AnimationStopBehavior::SetToFinalValue);
        let _ = visual.StartAnimation(&HSTRING::from("Scale"), &scale);
    }
    if animate_translation
        && let Ok(trans) = compositor.CreateVector3KeyFrameAnimation()
    {
        let _ = trans.InsertExpressionKeyFrame(0.0, &HSTRING::from("this.StartingValue"));
        let _ = trans.InsertKeyFrameWithEasingFunction(
            1.0,
            Vector3 { X: 0.0, Y: 0.0, Z: 0.0 },
            &ease_ret,
        );
        let _ = trans.SetDuration(timespan_ms(scale_ms));
        if scale_delay_ms > 0 {
            let _ = trans.SetDelayTime(timespan_ms(scale_delay_ms));
            let _ = trans.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay);
        }
        let _ = trans.SetStopBehavior(AnimationStopBehavior::SetToFinalValue);
        let _ = visual.StartAnimation(&HSTRING::from("Translation"), &trans);
    }
    if let Ok(fade) = compositor.CreateScalarKeyFrameAnimation() {
        let _ = fade.InsertExpressionKeyFrame(0.0, &HSTRING::from("this.StartingValue"));
        let _ = fade.InsertKeyFrameWithEasingFunction(1.0, 1.0, &ease_ret);
        let _ = fade.SetDuration(timespan_ms(fade_ms));
        if fade_delay_ms > 0 {
            let _ = fade.SetDelayTime(timespan_ms(fade_delay_ms));
            let _ = fade.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay);
        }
        let _ = fade.SetStopBehavior(AnimationStopBehavior::SetToFinalValue);
        let _ = visual.StartAnimation(&HSTRING::from("Opacity"), &fade);
    }
}

/// Editorial top-left folder title fade & gentle vertical rise reveal.
///
/// Uses `AnimationDelayBehavior::SetInitialValueBeforeDelay` so the title stays cleanly at
/// `Opacity = 0.0` while the underlying category label fades out (zero 1.0 flash or title doubling!).
pub fn start_title_reveal(visual: &Visual, compositor: &Compositor, delay_ms: u32, dur_ms: u32) {
    let _ = visual.SetOpacity(1.0);
    if let Ok(props) = visual.Properties() {
        let _ = props.InsertVector3(
            &HSTRING::from("Translation"),
            Vector3 { X: 0.0, Y: 0.0, Z: 0.0 },
        );
    }
    let Ok(ease) = make_bezier(compositor, 0.16, 1.0, 0.30, 1.0) else {
        return;
    };
    if let Ok(trans) = compositor.CreateVector3KeyFrameAnimation() {
        let _ = trans.InsertKeyFrame(0.0, Vector3 { X: 0.0, Y: 6.0, Z: 0.0 });
        let _ = trans.InsertKeyFrameWithEasingFunction(1.0, Vector3 { X: 0.0, Y: 0.0, Z: 0.0 }, &ease);
        let _ = trans.SetDuration(timespan_ms(dur_ms));
        let _ = trans.SetStopBehavior(AnimationStopBehavior::SetToFinalValue);
        if delay_ms > 0 {
            let _ = trans.SetDelayTime(timespan_ms(delay_ms));
            let _ = trans.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay);
        }
        let _ = visual.StartAnimation(&HSTRING::from("Translation"), &trans);
    }
    if let Ok(fade) = compositor.CreateScalarKeyFrameAnimation() {
        let _ = fade.InsertKeyFrame(0.0, 0.0);
        let _ = fade.InsertKeyFrameWithEasingFunction(1.0, 1.0, &ease);
        let _ = fade.SetDuration(timespan_ms(dur_ms.saturating_sub(15).max(115)));
        let _ = fade.SetStopBehavior(AnimationStopBehavior::SetToFinalValue);
        if delay_ms > 0 {
            let _ = fade.SetDelayTime(timespan_ms(delay_ms));
            let _ = fade.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay);
        }
        let _ = visual.StartAnimation(&HSTRING::from("Opacity"), &fade);
    }
}

/// Subtle per-icon radial petal micro-spread using `SetInitialValueBeforeDelay` so delayed icons
/// start seamlessly at their pulled-in origin rather than flashing at `(1.0, 0)` and snapping back!
pub fn start_icon_micro_spread(
    visual: &Visual,
    compositor: &Compositor,
    icon_rect: RectF,
    origin_cx: f64,
    origin_cy: f64,
    delay_ms: u32,
) {
    let _ = visual.SetScale(Vector3 { X: 1.0, Y: 1.0, Z: 1.0 });
    let _ = visual.SetOpacity(1.0);
    if let Ok(props) = visual.Properties() {
        let _ = props.InsertVector3(
            &HSTRING::from("Translation"),
            Vector3 { X: 0.0, Y: 0.0, Z: 0.0 },
        );
    }
    let Ok(ease) = make_bezier(compositor, 0.20, 1.0, 0.32, 1.0) else {
        return;
    };
    let _ = visual.SetCenterPoint(Vector3 {
        X: (icon_rect.w * 0.5) as f32,
        Y: (icon_rect.h * 0.5) as f32,
        Z: 0.0,
    });
    let vx = icon_rect.cx() - origin_cx;
    let vy = icon_rect.cy() - origin_cy;
    let dist = (vx * vx + vy * vy).sqrt().max(1.0);
    let pull = (dist * 0.025).clamp(3.0, 10.0);
    let start_tx = (-vx / dist * pull) as f32;
    let start_ty = (-vy / dist * pull) as f32;

    if let Ok(trans) = compositor.CreateVector3KeyFrameAnimation() {
        let _ = trans.InsertKeyFrame(0.0, Vector3 { X: start_tx, Y: start_ty, Z: 0.0 });
        let _ = trans.InsertKeyFrameWithEasingFunction(
            1.0,
            Vector3 { X: 0.0, Y: 0.0, Z: 0.0 },
            &ease,
        );
        let _ = trans.SetDuration(timespan_ms(225));
        let _ = trans.SetStopBehavior(AnimationStopBehavior::SetToFinalValue);
        if delay_ms > 0 {
            let _ = trans.SetDelayTime(timespan_ms(delay_ms));
            let _ = trans.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay);
        }
        let _ = visual.StartAnimation(&HSTRING::from("Translation"), &trans);
    }
    if let Ok(scale) = compositor.CreateVector3KeyFrameAnimation() {
        let _ = scale.InsertKeyFrame(0.0, Vector3 { X: 0.92, Y: 0.92, Z: 1.0 });
        let _ = scale.InsertKeyFrameWithEasingFunction(
            1.0,
            Vector3 { X: 1.0, Y: 1.0, Z: 1.0 },
            &ease,
        );
        let _ = scale.SetDuration(timespan_ms(225));
        let _ = scale.SetStopBehavior(AnimationStopBehavior::SetToFinalValue);
        if delay_ms > 0 {
            let _ = scale.SetDelayTime(timespan_ms(delay_ms));
            let _ = scale.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay);
        }
        let _ = visual.StartAnimation(&HSTRING::from("Scale"), &scale);
    }
}

/// Stops all morph animations on `visual` and restores exact native identity state (`100%` lossless).
pub fn reset_visual_clean(visual: &Visual) {
    let _ = visual.StopAnimation(&HSTRING::from("CenterPoint"));
    let _ = visual.StopAnimation(&HSTRING::from("Scale"));
    let _ = visual.StopAnimation(&HSTRING::from("Translation"));
    let _ = visual.StopAnimation(&HSTRING::from("Opacity"));
    let _ = visual.SetScale(Vector3 { X: 1.0, Y: 1.0, Z: 1.0 });
    let _ = visual.SetOpacity(1.0);
    if let Ok(props) = visual.Properties() {
        let _ = props.InsertVector3(
            &HSTRING::from("Translation"),
            Vector3 { X: 0.0, Y: 0.0, Z: 0.0 },
        );
    }
}

/// Callback invoked when `PointerPressed` bubbles through `PageRoot` (`handledEventsToo = true`).
pub type PointerArgsCallback = Arc<dyn Fn(*mut c_void) + Send + Sync + 'static>;
/// Callback invoked on `LayoutUpdated`.
pub type SimpleNotifyCallback = Arc<dyn Fn() + Send + Sync + 'static>;

/// Dual-interface COM object implementing BOTH `IReference<PointerEventHandler>` (`IInspectable` +
/// `get_Value`, primary vtable at offset 0) AND `IPointerEventHandler` (secondary vtable at offset 8)
/// so `UIElement::AddHandler(PointerPressedEvent, IInspectable* handler, /*handledEventsToo=*/true)`
/// succeeds cleanly across every WinRT unboxing path!
#[repr(C)]
pub struct PointerPressedDelegate {
    ref_vtbl: *const IReferenceDelegateVtbl,
    handler_vtbl: *const WinRtDelegateVtbl,
    refs: AtomicU32,
    on_args: PointerArgsCallback,
}

static PTR_REF_VTBL: IReferenceDelegateVtbl = IReferenceDelegateVtbl {
    base: IInspectableVtbl {
        base: IUnknownVtbl {
            QueryInterface: ptr_insp_qi,
            AddRef: ptr_insp_add_ref,
            Release: ptr_insp_release,
        },
        GetIids: ptr_get_iids,
        GetRuntimeClassName: ptr_get_runtime_class_name,
        GetTrustLevel: ptr_get_trust_level,
    },
    get_Value: ptr_ref_get_value,
};

static PTR_HANDLER_VTBL: WinRtDelegateVtbl = WinRtDelegateVtbl {
    base: IUnknownVtbl {
        QueryInterface: ptr_handler_qi,
        AddRef: ptr_handler_add_ref,
        Release: ptr_handler_release,
    },
    Invoke: ptr_handler_invoke,
};

impl PointerPressedDelegate {
    pub fn create(on_args: PointerArgsCallback) -> ComPtr<IInspectableVtbl> {
        let boxed = Box::new(Self {
            ref_vtbl: &raw const PTR_REF_VTBL,
            handler_vtbl: &raw const PTR_HANDLER_VTBL,
            refs: AtomicU32::new(1),
            on_args,
        });
        let raw = Box::into_raw(boxed).cast::<c_void>();
        // SAFETY: Newly allocated valid `PointerPressedDelegate` with `refs == 1`;
        // `IReferenceDelegateVtbl` starts with `IInspectableVtbl` at offset 0.
        unsafe { ComPtr::from_raw(raw) }.unwrap_or_else(|| unreachable!())
    }

    unsafe fn handler_iface(base: *mut Self) -> *mut c_void {
        // SAFETY: `handler_vtbl` is the second field inside `#[repr(C)] PointerPressedDelegate`.
        unsafe { (&raw mut (*base).handler_vtbl).cast::<c_void>() }
    }

    unsafe fn from_handler_iface(ptr: *mut c_void) -> *mut Self {
        let offset = std::mem::offset_of!(Self, handler_vtbl);
        // SAFETY: Reverses the field offset within `PointerPressedDelegate`.
        unsafe { ptr.cast::<u8>().sub(offset).cast::<Self>() }
    }
}

unsafe extern "system" fn ptr_insp_qi(
    this: *mut c_void,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    if this.is_null() || riid.is_null() || ppv.is_null() {
        return E_POINTER;
    }
    // SAFETY: Valid COM pointer and out-pointers.
    unsafe {
        *ppv = std::ptr::null_mut();
        let iid = *riid;
        if iid == IID_IUNKNOWN
            || iid == IID_IINSPECTABLE
            || iid == IID_IREFERENCE_POINTEREVENTHANDLER
            || iid == IID_IAGILEOBJECT
        {
            ptr_insp_add_ref(this);
            *ppv = this;
            S_OK
        } else if iid == IID_IPOINTEREVENTHANDLER {
            ptr_insp_add_ref(this);
            *ppv = PointerPressedDelegate::handler_iface(this.cast::<PointerPressedDelegate>());
            S_OK
        } else {
            E_NOINTERFACE
        }
    }
}

unsafe extern "system" fn ptr_ref_get_value(
    this: *mut c_void,
    value: *mut *mut c_void,
) -> HRESULT {
    if this.is_null() || value.is_null() {
        return E_POINTER;
    }
    // SAFETY: Returns AddRef'd `IPointerEventHandler*` (secondary vtable) for `IReference::get_Value`.
    unsafe {
        ptr_insp_add_ref(this);
        *value = PointerPressedDelegate::handler_iface(this.cast::<PointerPressedDelegate>());
    }
    S_OK
}

unsafe extern "system" fn ptr_insp_add_ref(this: *mut c_void) -> u32 {
    if this.is_null() {
        return 0;
    }
    // SAFETY: `this` points to a live `PointerPressedDelegate`.
    let me = unsafe { &*(this.cast::<PointerPressedDelegate>()) };
    me.refs.fetch_add(1, Ordering::Relaxed) + 1
}

unsafe extern "system" fn ptr_insp_release(this: *mut c_void) -> u32 {
    if this.is_null() {
        return 0;
    }
    // SAFETY: `this` points to a live `PointerPressedDelegate` allocated via `Box::into_raw`.
    unsafe {
        let me = &*(this.cast::<PointerPressedDelegate>());
        let prev = me.refs.fetch_sub(1, Ordering::AcqRel);
        if prev == 1 {
            std::sync::atomic::fence(Ordering::Acquire);
            drop(Box::from_raw(this.cast::<PointerPressedDelegate>()));
            0
        } else {
            prev.saturating_sub(1)
        }
    }
}

unsafe extern "system" fn ptr_get_iids(
    _this: *mut c_void,
    count: *mut u32,
    iids: *mut *mut GUID,
) -> HRESULT {
    if !count.is_null() {
        // SAFETY: Valid out-pointer.
        unsafe { *count = 0 };
    }
    if !iids.is_null() {
        // SAFETY: Valid out-pointer.
        unsafe { *iids = std::ptr::null_mut() };
    }
    S_OK
}

unsafe extern "system" fn ptr_get_runtime_class_name(
    _this: *mut c_void,
    name: *mut *mut c_void,
) -> HRESULT {
    if name.is_null() {
        return E_POINTER;
    }
    let hs = HSTRING::from("Windows.Foundation.IReference`1<Windows.UI.Xaml.Input.PointerEventHandler>");
    // SAFETY: Transfers owned WinRT `HSTRING` handle (`#[repr(transparent)]` pointer) to COM caller.
    unsafe { *name = std::mem::transmute::<HSTRING, *mut c_void>(hs) };
    S_OK
}

unsafe extern "system" fn ptr_get_trust_level(_this: *mut c_void, level: *mut i32) -> HRESULT {
    if !level.is_null() {
        // SAFETY: `BaseTrust = 0`.
        unsafe { *level = 0 };
    }
    S_OK
}

unsafe extern "system" fn ptr_handler_qi(
    this: *mut c_void,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    if this.is_null() {
        return E_POINTER;
    }
    // SAFETY: Adjusts secondary vtable pointer back to primary `PointerPressedDelegate`.
    let base = unsafe { PointerPressedDelegate::from_handler_iface(this).cast::<c_void>() };
    // SAFETY: Delegates to `ptr_insp_qi`.
    unsafe { ptr_insp_qi(base, riid, ppv) }
}

unsafe extern "system" fn ptr_handler_add_ref(this: *mut c_void) -> u32 {
    if this.is_null() {
        return 0;
    }
    // SAFETY: Adjusts secondary vtable pointer back to primary `PointerPressedDelegate`.
    let base = unsafe { PointerPressedDelegate::from_handler_iface(this).cast::<c_void>() };
    // SAFETY: Delegates to `ptr_insp_add_ref`.
    unsafe { ptr_insp_add_ref(base) }
}

unsafe extern "system" fn ptr_handler_release(this: *mut c_void) -> u32 {
    if this.is_null() {
        return 0;
    }
    // SAFETY: Adjusts secondary vtable pointer back to primary `PointerPressedDelegate`.
    let base = unsafe { PointerPressedDelegate::from_handler_iface(this).cast::<c_void>() };
    // SAFETY: Delegates to `ptr_insp_release`.
    unsafe { ptr_insp_release(base) }
}

unsafe extern "system" fn ptr_handler_invoke(
    this: *mut c_void,
    _sender: *mut c_void,
    args: *mut c_void,
) -> HRESULT {
    if this.is_null() {
        return S_OK;
    }
    // SAFETY: Adjusts secondary vtable pointer back to primary `PointerPressedDelegate`.
    let base = unsafe { PointerPressedDelegate::from_handler_iface(this) };
    // SAFETY: `base` is alive while WinRT invokes this handler.
    let cb = unsafe { Arc::clone(&(*base).on_args) };
    let _ = catch_unwind(AssertUnwindSafe(move || cb(args)));
    S_OK
}

/// Lightweight COM `IEventHandler<IInspectable*>` delegate for `StartFolderModal.LayoutUpdated`.
#[repr(C)]
pub struct MorphLayoutDelegate {
    vtbl: &'static WinRtDelegateVtbl,
    refs: AtomicU32,
    on_notify: SimpleNotifyCallback,
}

static LAYOUT_VTBL: WinRtDelegateVtbl = WinRtDelegateVtbl {
    base: IUnknownVtbl {
        QueryInterface: lay_qi,
        AddRef: lay_add_ref,
        Release: lay_release,
    },
    Invoke: lay_invoke,
};

impl MorphLayoutDelegate {
    pub fn create(on_notify: SimpleNotifyCallback) -> ComPtr<WinRtDelegateVtbl> {
        let boxed = Box::new(Self {
            vtbl: &LAYOUT_VTBL,
            refs: AtomicU32::new(1),
            on_notify,
        });
        let raw = Box::into_raw(boxed).cast::<c_void>();
        // SAFETY: Newly allocated valid `MorphLayoutDelegate` with `refs == 1`.
        unsafe { ComPtr::from_raw(raw) }.unwrap_or_else(|| unreachable!())
    }
}

unsafe extern "system" fn lay_qi(
    this: *mut c_void,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    if this.is_null() || riid.is_null() || ppv.is_null() {
        return E_POINTER;
    }
    // SAFETY: Valid COM pointer and out-pointers.
    unsafe {
        *ppv = std::ptr::null_mut();
        let iid = *riid;
        if iid == IID_IUNKNOWN || iid == IID_IEVENTHANDLER_INSPECTABLE || iid == IID_IAGILEOBJECT {
            lay_add_ref(this);
            *ppv = this;
            S_OK
        } else {
            E_NOINTERFACE
        }
    }
}

unsafe extern "system" fn lay_add_ref(this: *mut c_void) -> u32 {
    if this.is_null() {
        return 0;
    }
    // SAFETY: `this` points to a live `MorphLayoutDelegate`.
    let me = unsafe { &*(this.cast::<MorphLayoutDelegate>()) };
    me.refs.fetch_add(1, Ordering::Relaxed) + 1
}

unsafe extern "system" fn lay_release(this: *mut c_void) -> u32 {
    if this.is_null() {
        return 0;
    }
    // SAFETY: `this` points to a live `MorphLayoutDelegate`.
    unsafe {
        let me = &*(this.cast::<MorphLayoutDelegate>());
        let prev = me.refs.fetch_sub(1, Ordering::AcqRel);
        if prev == 1 {
            std::sync::atomic::fence(Ordering::Acquire);
            drop(Box::from_raw(this.cast::<MorphLayoutDelegate>()));
            0
        } else {
            prev.saturating_sub(1)
        }
    }
}

unsafe extern "system" fn lay_invoke(
    this: *mut c_void,
    _sender: *mut c_void,
    _args: *mut c_void,
) -> HRESULT {
    if this.is_null() {
        return S_OK;
    }
    // SAFETY: `this` is alive while WinRT invokes it.
    let cb = unsafe { Arc::clone(&(*this.cast::<MorphLayoutDelegate>()).on_notify) };
    let _ = catch_unwind(AssertUnwindSafe(move || cb()));
    S_OK
}

/// Lightweight COM `Windows.UI.Xaml.IDependencyPropertyChangedCallback` delegate for instant,
/// zero-polling notification of `Visibility` / `IsHitTestVisible` state changes even when XAML
/// skips `LayoutUpdated` (e.g. `LevelTwo -> LevelOne` back navigation).
#[repr(C)]
pub struct DependencyPropertyChangedDelegate {
    vtbl: &'static WinRtDelegateVtbl,
    refs: AtomicU32,
    on_notify: SimpleNotifyCallback,
}

static DP_CHANGED_VTBL: WinRtDelegateVtbl = WinRtDelegateVtbl {
    base: IUnknownVtbl {
        QueryInterface: dp_qi,
        AddRef: dp_add_ref,
        Release: dp_release,
    },
    Invoke: dp_invoke,
};

impl DependencyPropertyChangedDelegate {
    pub fn create(on_notify: SimpleNotifyCallback) -> ComPtr<WinRtDelegateVtbl> {
        let boxed = Box::new(Self {
            vtbl: &DP_CHANGED_VTBL,
            refs: AtomicU32::new(1),
            on_notify,
        });
        let raw = Box::into_raw(boxed).cast::<c_void>();
        // SAFETY: Newly allocated valid `DependencyPropertyChangedDelegate` with `refs == 1`.
        unsafe { ComPtr::from_raw(raw) }.unwrap_or_else(|| unreachable!())
    }
}

unsafe extern "system" fn dp_qi(
    this: *mut c_void,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    if this.is_null() || riid.is_null() || ppv.is_null() {
        return E_POINTER;
    }
    // SAFETY: Valid COM pointer and out-pointers.
    unsafe {
        *ppv = std::ptr::null_mut();
        let iid = *riid;
        if iid == IID_IUNKNOWN
            || iid == IID_IDEPENDENCYPROPERTYCHANGEDCALLBACK
            || iid == IID_IAGILEOBJECT
        {
            dp_add_ref(this);
            *ppv = this;
            S_OK
        } else {
            E_NOINTERFACE
        }
    }
}

unsafe extern "system" fn dp_add_ref(this: *mut c_void) -> u32 {
    if this.is_null() {
        return 0;
    }
    // SAFETY: `this` points to a live `DependencyPropertyChangedDelegate`.
    let me = unsafe { &*(this.cast::<DependencyPropertyChangedDelegate>()) };
    me.refs.fetch_add(1, Ordering::Relaxed) + 1
}

unsafe extern "system" fn dp_release(this: *mut c_void) -> u32 {
    if this.is_null() {
        return 0;
    }
    // SAFETY: `this` points to a live `DependencyPropertyChangedDelegate`.
    unsafe {
        let me = &*(this.cast::<DependencyPropertyChangedDelegate>());
        let prev = me.refs.fetch_sub(1, Ordering::AcqRel);
        if prev == 1 {
            std::sync::atomic::fence(Ordering::Acquire);
            drop(Box::from_raw(this.cast::<DependencyPropertyChangedDelegate>()));
            0
        } else {
            prev.saturating_sub(1)
        }
    }
}

unsafe extern "system" fn dp_invoke(
    this: *mut c_void,
    _sender: *mut c_void,
    _dp: *mut c_void,
) -> HRESULT {
    if this.is_null() {
        return S_OK;
    }
    // SAFETY: `this` is alive while WinRT invokes it.
    let cb = unsafe { Arc::clone(&(*this.cast::<DependencyPropertyChangedDelegate>()).on_notify) };
    let _ = catch_unwind(AssertUnwindSafe(move || cb()));
    S_OK
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origin_morph_maps_exact_centers_across_all_quadrants() {
        let target = RectF {
            x: 32.0,
            y: 12.0,
            w: 768.0,
            h: 360.0,
        };
        let top_left = RectF { x: 36.0, y: 80.0, w: 156.0, h: 156.0 };
        let bottom_right = RectF { x: 636.0, y: 520.0, w: 156.0, h: 156.0 };
        let tf_tl = compute_origin_morph(top_left, target);
        let tf_br = compute_origin_morph(bottom_right, target);

        // Verify Start point (CenterPoint + Translation) lands on exact origin center!
        assert!((f64::from(tf_tl.center_x + tf_tl.dx) - top_left.cx()).abs() < 0.01);
        assert!((f64::from(tf_tl.center_y + tf_tl.dy) - top_left.cy()).abs() < 0.01);
        assert!((f64::from(tf_br.center_x + tf_br.dx) - bottom_right.cx()).abs() < 0.01);
        assert!((f64::from(tf_br.center_y + tf_br.dy) - bottom_right.cy()).abs() < 0.01);
        assert!(tf_tl.dx < -200.0 && tf_br.dx > 200.0);
        assert!(tf_br.dy > 250.0);
        assert!((0.22..=0.50).contains(&tf_tl.s0));

        // ContentControl-local morph keeps CenterPoint at `(w/2, h/2)` so `(target.x + cx + dx, target.y + cy + dy) == origin.center`.
        let ctf = compute_content_origin_morph(bottom_right, target);
        assert!((f64::from(ctf.center_x) - target.w * 0.5).abs() < 0.01);
        assert!((f64::from(ctf.center_y) - target.h * 0.5).abs() < 0.01);
        assert!((target.x + f64::from(ctf.center_x + ctf.dx) - bottom_right.cx()).abs() < 0.01);
        assert!((target.y + f64::from(ctf.center_y + ctf.dy) - bottom_right.cy()).abs() < 0.01);
    }

    #[test]
    fn spring_curve_is_smooth_and_critically_damped_adjacent() {
        assert_eq!(spring_progress(0.0, 0.90), 0.0);
        assert_eq!(spring_progress(1.0, 0.90), 1.0);
        let peak = (1..100)
            .map(|i| spring_progress(f64::from(i) / 100.0, 0.90))
            .fold(0.0_f64, f64::max);
        assert!((0.999..1.01).contains(&peak), "zeta=0.90 peak={peak}");
    }

    #[test]
    fn close_recede_dissolves_before_colliding_with_category_card() {
        // Productivity tile (48, 434, 156x156) closing from full-width (28, -40, 776x401).
        let origin = RectF { x: 48.0, y: 434.0, w: 156.0, h: 156.0 };
        let target = RectF { x: 28.0, y: -40.0, w: 776.0, h: 401.0 };
        let ctf = compute_content_origin_morph(origin, target);
        let (end_dx, end_dy, end_scale) = compute_close_recede_target(ctf);
        assert!((0.65..=0.78).contains(&end_scale), "avoid noisy miniature shrink: {end_scale}");
        assert!(end_dx < 0.0 && end_dx.abs() < ctf.dx.abs() * 0.40);
        assert!(end_dy > 0.0 && end_dy.abs() < ctf.dy.abs() * 0.40);
        let fade_ms = folder_close_fade_ms(255);
        assert!((90..=112).contains(&fade_ms), "close fade_ms={fade_ms}");
    }

    #[test]
    fn pointer_delegate_supports_dual_iinspectable_and_ipointereventhandler_qi() {
        let count = Arc::new(AtomicU32::new(0));
        let c = Arc::clone(&count);
        let deleg = PointerPressedDelegate::create(Arc::new(move |_| {
            c.fetch_add(1, Ordering::Relaxed);
        }));
        // SAFETY: Exercises standard COM QI across both vtables and verifies refcount cleanup.
        unsafe {
            let iid = IID_IPOINTEREVENTHANDLER;
            let mut hptr: *mut c_void = std::ptr::null_mut();
            let hr = (deleg.vtbl().base.QueryInterface)(
                deleg.as_raw(),
                &raw const iid,
                &raw mut hptr,
            );
            assert!(hr.is_ok() && !hptr.is_null() && hptr != deleg.as_raw());
            let hvtbl = *(hptr.cast::<*const WinRtDelegateVtbl>());
            assert!(((*hvtbl).Invoke)(hptr, std::ptr::null_mut(), std::ptr::null_mut()).is_ok());
            assert_eq!(count.load(Ordering::Relaxed), 1);
            assert_eq!(((*hvtbl).base.Release)(hptr), 1);
        }
        drop(deleg);
    }

    #[test]
    fn dp_changed_delegate_supports_callback_qi_and_invoke() {
        let count = Arc::new(AtomicU32::new(0));
        let c = Arc::clone(&count);
        let deleg = DependencyPropertyChangedDelegate::create(Arc::new(move || {
            c.fetch_add(1, Ordering::Relaxed);
        }));
        // SAFETY: Exercises COM QI for `IDependencyPropertyChangedCallback` and Invoke.
        unsafe {
            let iid = IID_IDEPENDENCYPROPERTYCHANGEDCALLBACK;
            let mut ptr: *mut c_void = std::ptr::null_mut();
            let hr = (deleg.vtbl().base.QueryInterface)(deleg.as_raw(), &raw const iid, &raw mut ptr);
            assert!(hr.is_ok() && ptr == deleg.as_raw());
            assert!((deleg.vtbl().Invoke)(ptr, std::ptr::null_mut(), std::ptr::null_mut()).is_ok());
            assert_eq!(count.load(Ordering::Relaxed), 1);
            assert_eq!((deleg.vtbl().base.Release)(ptr), 1);
        }
        drop(deleg);
    }
}
