use std::num::NonZeroU32;

/// Clamp a u32 length to the i32 range so torus/grid math never wraps.
pub(crate) fn clamp_u32_to_i32(v: u32) -> i32 {
    v.min(i32::MAX as u32).cast_signed()
}

/// Clamp a non-zero u32 length to the i32 range.
#[expect(
    clippy::non_zero_suggestions,
    reason = "std has no NonZeroI32::clamp_u32_to_i32; keep the u32 helper shared with grid_dim"
)]
pub(crate) fn clamp_non_zero_u32_to_i32(v: NonZeroU32) -> i32 {
    clamp_u32_to_i32(v.get())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamps_to_i32_max() {
        assert_eq!(clamp_u32_to_i32(u32::MAX), i32::MAX);
        assert_eq!(clamp_u32_to_i32(i32::MAX as u32), i32::MAX);
        assert_eq!(clamp_u32_to_i32(5), 5);
    }
}
