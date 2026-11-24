//! OS-agnostic OLE/desktop drag-and-drop contracts and safe drop-effect negotiation.

use std::ops::{BitAnd, BitOr};
use std::path::PathBuf;

use deskr_core::{BoxId, ItemId, TabId};

use crate::PlatformError;

/// Negotiated drag-and-drop operation effect matching OLE `DROPEFFECT_*`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum DropEffect {
    /// Drop target rejects the payload (`DROPEFFECT_NONE`).
    #[default]
    None,
    /// Copy items into target (`DROPEFFECT_COPY`).
    Copy,
    /// Move items into target (`DROPEFFECT_MOVE`).
    Move,
    /// Create shortcut/link to items (`DROPEFFECT_LINK`).
    Link,
}

/// Bitmask of allowed [`DropEffect`] operations during a drag session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct DropEffectMask(u8);

impl DropEffectMask {
    /// No effects allowed (`0`).
    pub const NONE: Self = Self(0);
    /// Copy allowed (`1`).
    pub const COPY: Self = Self(1 << 0);
    /// Move allowed (`1 << 1`).
    pub const MOVE: Self = Self(1 << 1);
    /// Link/shortcut allowed (`1 << 2`).
    pub const LINK: Self = Self(1 << 2);
    /// Copy, Move, and Link allowed.
    pub const ALL: Self = Self(Self::COPY.0 | Self::MOVE.0 | Self::LINK.0);

    /// Creates a mask containing only known effect bits.
    #[must_use]
    pub const fn from_bits_truncate(bits: u8) -> Self {
        Self(bits & Self::ALL.0)
    }

    /// Returns raw bitmask representation.
    #[must_use]
    pub const fn bits(self) -> u8 {
        self.0
    }

    /// Returns `true` when `other` bits are all present in `self`.
    #[must_use]
    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }

    /// Returns `true` when `effect` is permitted by this mask.
    #[must_use]
    pub const fn allows(self, effect: DropEffect) -> bool {
        match effect {
            DropEffect::None => true,
            DropEffect::Copy => self.contains(Self::COPY),
            DropEffect::Move => self.contains(Self::MOVE),
            DropEffect::Link => self.contains(Self::LINK),
        }
    }
}

impl BitOr for DropEffectMask {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self::Output {
        Self(self.0 | rhs.0)
    }
}

impl BitAnd for DropEffectMask {
    type Output = Self;

    fn bitand(self, rhs: Self) -> Self::Output {
        Self(self.0 & rhs.0)
    }
}

/// Active keyboard and mouse modifiers sampled during a drag event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct DragModifiers {
    /// Control key held (`MK_CONTROL`).
    pub ctrl: bool,
    /// Shift key held (`MK_SHIFT`).
    pub shift: bool,
    /// Alt key held (`MK_ALT`).
    pub alt: bool,
    /// Left/primary mouse button down (`MK_LBUTTON`).
    pub primary_button: bool,
    /// Right/secondary mouse button down (`MK_RBUTTON`).
    pub secondary_button: bool,
}

/// Decoded external or internal drag payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DragPayload {
    /// One or more filesystem paths (`CF_HDROP`).
    Files(Vec<PathBuf>),
}

/// Target region inside a desktop box resolved during drag hit-testing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DropTargetHit {
    /// Pointer is not over an active drop region.
    None,
    /// Pointer is over a box tab slot (either a folder portal or a virtual reference box).
    BoxInsertion {
        /// Target box identifier.
        box_id: BoxId,
        /// Target tab identifier.
        tab_id: TabId,
        /// Optional item insertion index.
        insert_index: Option<usize>,
        /// Default effect requested by the tab when no modifier overrides it.
        preferred_effect: DropEffect,
        /// `true` for virtual/manual reference tabs (must never emit `DropEffect::Move`).
        is_virtual_box: bool,
    },
    /// Pointer is over an executable item tile ("open dropped files with this executable").
    ExecutableTile {
        /// Owning box identifier.
        box_id: BoxId,
        /// Owning tab identifier.
        tab_id: TabId,
        /// Target executable item identifier.
        item_id: ItemId,
        /// Resolved executable path.
        target_path: PathBuf,
    },
}

impl DropTargetHit {
    /// Returns the maximum [`DropEffectMask`] allowed for this hit target.
    #[must_use]
    pub const fn max_allowed_mask(&self) -> DropEffectMask {
        match self {
            Self::None => DropEffectMask::NONE,
            // Safety invariant: NEVER allow Move for executable-tile or virtual-box drops.
            Self::ExecutableTile { .. }
            | Self::BoxInsertion {
                is_virtual_box: true,
                ..
            } => DropEffectMask(DropEffectMask::COPY.bits() | DropEffectMask::LINK.bits()),
            Self::BoxInsertion {
                is_virtual_box: false,
                ..
            } => DropEffectMask::ALL,
        }
    }

    /// Returns the hit target's default preferred effect when no modifier key overrides it.
    #[must_use]
    pub const fn default_effect(&self) -> DropEffect {
        match self {
            Self::None => DropEffect::None,
            Self::ExecutableTile { .. } => DropEffect::Copy,
            Self::BoxInsertion {
                preferred_effect,
                is_virtual_box: true,
                ..
            } => match preferred_effect {
                DropEffect::Move => DropEffect::Copy,
                other => *other,
            },
            Self::BoxInsertion {
                preferred_effect,
                is_virtual_box: false,
                ..
            } => *preferred_effect,
        }
    }
}

/// Visual and OLE feedback returned from a [`DropTargetHandler`] callback.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DropFeedback {
    /// Negotiated OLE drop effect returned to the drag source.
    pub effect: DropEffect,
    /// Resolved hit region for hover highlight rendering.
    pub hit: DropTargetHit,
}

impl Default for DropFeedback {
    fn default() -> Self {
        Self {
            effect: DropEffect::None,
            hit: DropTargetHit::None,
        }
    }
}

/// High-level drag-and-drop event emitted by an OS drop target wrapper.
#[derive(Debug, Clone, PartialEq)]
pub enum DragDropEvent {
    /// Drag entered `hwnd` with decoded `payload`.
    DragEnter {
        /// Target native window handle (`HWND` as `isize`).
        hwnd: isize,
        /// Window-local X coordinate in DIPs.
        x_dip: f32,
        /// Window-local Y coordinate in DIPs.
        y_dip: f32,
        /// Decoded drag payload.
        payload: DragPayload,
        /// Active key/mouse modifiers.
        modifiers: DragModifiers,
        /// Allowed effects offered by the drag source.
        allowed: DropEffectMask,
    },
    /// Drag moved inside `hwnd`.
    DragOver {
        /// Target native window handle (`HWND` as `isize`).
        hwnd: isize,
        /// Window-local X coordinate in DIPs.
        x_dip: f32,
        /// Window-local Y coordinate in DIPs.
        y_dip: f32,
        /// Active key/mouse modifiers.
        modifiers: DragModifiers,
        /// Allowed effects offered by the drag source.
        allowed: DropEffectMask,
    },
    /// Drag left `hwnd` or was cancelled.
    DragLeave {
        /// Target native window handle (`HWND` as `isize`).
        hwnd: isize,
    },
    /// Drag payload was dropped onto `hwnd`.
    Drop {
        /// Target native window handle (`HWND` as `isize`).
        hwnd: isize,
        /// Window-local X coordinate in DIPs.
        x_dip: f32,
        /// Window-local Y coordinate in DIPs.
        y_dip: f32,
        /// Decoded drag payload.
        payload: DragPayload,
        /// Active key/mouse modifiers.
        modifiers: DragModifiers,
        /// Allowed effects offered by the drag source.
        allowed: DropEffectMask,
        /// Final negotiated drop effect.
        effect: DropEffect,
    },
}

/// Result of an outbound drag-and-drop operation initiated by `deskr`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragOutOutcome {
    /// Drop target accepted the drag with the returned effect.
    Completed(DropEffect),
    /// User cancelled the drag (e.g., pressed Escape or dropped on invalid target).
    Cancelled,
}

/// Pure Explorer-compatible drop effect negotiation enforcing safety invariants.
///
/// Guarantees [`DropEffect::Move`] is NEVER returned for [`DropTargetHit::ExecutableTile`]
/// or virtual-box [`DropTargetHit::BoxInsertion`] (`is_virtual_box == true`) drops,
/// even when the user holds `Shift`.
#[must_use]
pub fn negotiate_drop_effect(
    allowed: DropEffectMask,
    modifiers: DragModifiers,
    hit: &DropTargetHit,
) -> DropEffect {
    let effective = allowed & hit.max_allowed_mask();
    if effective == DropEffectMask::NONE {
        return DropEffect::None;
    }

    let order: [DropEffect; 3] = if (modifiers.ctrl && modifiers.shift) || modifiers.alt {
        [DropEffect::Link, DropEffect::Copy, DropEffect::Move]
    } else if modifiers.ctrl {
        [DropEffect::Copy, DropEffect::Link, DropEffect::Move]
    } else if modifiers.shift {
        [DropEffect::Move, DropEffect::Copy, DropEffect::Link]
    } else {
        match hit.default_effect() {
            DropEffect::Move => [DropEffect::Move, DropEffect::Copy, DropEffect::Link],
            DropEffect::Link => [DropEffect::Link, DropEffect::Copy, DropEffect::Move],
            DropEffect::Copy | DropEffect::None => {
                [DropEffect::Copy, DropEffect::Move, DropEffect::Link]
            }
        }
    };

    for candidate in order {
        if effective.allows(candidate) {
            return candidate;
        }
    }
    DropEffect::None
}

/// Callback sink invoked on the UI STA thread during an OLE drop session.
pub trait DropTargetHandler {
    /// Handles initial drag entry with decoded payload.
    fn on_drag_enter(
        &mut self,
        hwnd: isize,
        x_dip: f32,
        y_dip: f32,
        payload: &DragPayload,
        modifiers: DragModifiers,
        allowed: DropEffectMask,
    ) -> DropFeedback;

    /// Handles drag cursor movement over `hwnd`.
    fn on_drag_over(
        &mut self,
        hwnd: isize,
        x_dip: f32,
        y_dip: f32,
        modifiers: DragModifiers,
        allowed: DropEffectMask,
    ) -> DropFeedback;

    /// Handles drag exit or cancellation.
    fn on_drag_leave(&mut self, hwnd: isize);

    /// Handles final payload drop onto `hwnd`.
    fn on_drop(
        &mut self,
        hwnd: isize,
        x_dip: f32,
        y_dip: f32,
        payload: &DragPayload,
        modifiers: DragModifiers,
        allowed: DropEffectMask,
    ) -> DropFeedback;
}

/// OS drag-and-drop registration and outbound file-drag host.
pub trait DragDropHost {
    /// Registers `hwnd` as an OLE drop target forwarding events to `handler`.
    fn register_drop_target(
        &mut self,
        hwnd: isize,
        handler: Box<dyn DropTargetHandler>,
    ) -> Result<(), PlatformError>;

    /// Revokes OLE drop-target registration for `hwnd`.
    fn revoke_drop_target(&mut self, hwnd: isize) -> Result<(), PlatformError>;

    /// Starts a synchronous modal drag operation for `paths` with `allowed` effects.
    fn start_file_drag(
        &mut self,
        paths: &[PathBuf],
        allowed: DropEffectMask,
    ) -> Result<DragOutOutcome, PlatformError>;
}

#[cfg(test)]
#[path = "drag_drop_tests.rs"]
mod tests;
