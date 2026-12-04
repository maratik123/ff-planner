use crate::buildings::parse::building_def;
use crate::buildings::types::Rect;
use serde::{Deserialize, Serialize};
use slotmap::new_key_type;
use std::ops::{Add, AddAssign, Sub, SubAssign};

new_key_type! {
    /// Unique key for a placed building in a layout. Keys are never
    /// reused within a layout (slot generation bumps on removal), so a stale
    /// key safely resolves to `None`.
    pub(crate) struct InstanceId;
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default, Ord, PartialOrd,
)]
pub(crate) struct TilePos {
    pub(crate) x: i32,
    pub(crate) y: i32,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default, Ord, PartialOrd,
)]
pub(crate) enum Rotation {
    #[default]
    Zero,
    R90,
    R180,
    R270,
}

impl Rotation {
    pub(crate) fn dimensions(self, grid: Rect) -> Rect {
        match self {
            Self::Zero | Self::R180 => grid,
            Self::R90 | Self::R270 => Rect {
                width: grid.height,
                height: grid.width,
            },
        }
    }
}

impl From<Rotation> for u32 {
    fn from(value: Rotation) -> Self {
        match value {
            Rotation::Zero => 0,
            Rotation::R90 => 1,
            Rotation::R180 => 2,
            Rotation::R270 => 3,
        }
    }
}

impl From<u32> for Rotation {
    fn from(value: u32) -> Self {
        match value % 4 {
            0 => Self::Zero,
            1 => Self::R90,
            2 => Self::R180,
            3 => Self::R270,
            // The compiler knows value % 4 is in 0..=3, so this branch is never generated.
            _ => unreachable!("value % 4 is in 0..=3"),
        }
    }
}

impl Add for Rotation {
    type Output = Self;

    fn add(self, rhs: Self) -> Self::Output {
        u32::from(self).wrapping_add(u32::from(rhs)).into()
    }
}

impl AddAssign for Rotation {
    fn add_assign(&mut self, rhs: Self) {
        *self = *self + rhs;
    }
}

impl Sub for Rotation {
    type Output = Self;

    fn sub(self, rhs: Self) -> Self::Output {
        u32::from(self).wrapping_sub(rhs.into()).into()
    }
}

impl SubAssign for Rotation {
    fn sub_assign(&mut self, rhs: Self) {
        *self = *self - rhs;
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct PlacedBuilding {
    pub(crate) building_identifier: String,
    pub(crate) pos: TilePos,
    pub(crate) rotation: Rotation,
}

pub(crate) fn rotation_dims(building_identifier: &str, rotation: Rotation) -> Option<Rect> {
    let def = building_def(building_identifier)?;
    Some(rotation.dimensions(def.grid))
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU32;

    use super::*;

    #[test]
    fn rotation_dimensions() {
        let grid = Rect {
            width: NonZeroU32::new(5).expect("nonzero"),
            height: NonZeroU32::new(4).expect("nonzero"),
        };
        assert_eq!(Rotation::Zero.dimensions(grid), grid);
        assert_eq!(Rotation::R180.dimensions(grid), grid);
        assert_eq!(
            Rotation::R90.dimensions(grid),
            Rect {
                width: NonZeroU32::new(4).expect("nonzero"),
                height: NonZeroU32::new(5).expect("nonzero")
            }
        );
        assert_eq!(
            Rotation::R270.dimensions(grid),
            Rect {
                width: NonZeroU32::new(4).expect("nonzero"),
                height: NonZeroU32::new(5).expect("nonzero")
            }
        );
    }

    #[test]
    fn rotation_serializes_as_enum_variant() {
        let json = serde_json::to_string(&Rotation::R90).expect("serialize");
        assert_eq!(json, "\"R90\"");
        let back: Rotation = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, Rotation::R90);
    }

    #[test]
    fn rotation_add_wraps_modulo_4() {
        assert_eq!(Rotation::Zero + Rotation::R90, Rotation::R90);
        assert_eq!(Rotation::R270 + Rotation::R90, Rotation::Zero);
        assert_eq!(Rotation::R180 + Rotation::R180, Rotation::Zero);
        let mut r = Rotation::R270;
        r += Rotation::R90;
        assert_eq!(r, Rotation::Zero);
    }

    #[test]
    fn rotation_from_u32_wraps_modulo_4() {
        assert_eq!(Rotation::from(0), Rotation::Zero);
        assert_eq!(Rotation::from(1), Rotation::R90);
        assert_eq!(Rotation::from(2), Rotation::R180);
        assert_eq!(Rotation::from(3), Rotation::R270);
        assert_eq!(Rotation::from(4), Rotation::Zero);
        assert_eq!(Rotation::from(5), Rotation::R90);
        assert_eq!(Rotation::from(u32::MAX), Rotation::from(u32::MAX % 4));
    }
}
