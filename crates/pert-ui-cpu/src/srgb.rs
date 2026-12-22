//! The sRGB transfer function on 8-bit values, with lookup tables so that
//! per-pixel blending costs no transcendental functions.
use std::sync::OnceLock;

/// Linear light of each sRGB-encoded byte.
fn decoding() -> &'static [f32; 256] {
    static TABLE: OnceLock<[f32; 256]> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut table = [0.0; 256];
        for (byte, value) in table.iter_mut().enumerate() {
            *value = decode_continuous(byte as f64 / 255.0) as f32;
        }
        table
    })
}

/// The linear value at which encoding moves from each byte to the next: the
/// decoded midpoint `(k + 0.5) / 255` between encoded bytes `k` and `k + 1`.
fn thresholds() -> &'static [f32; 255] {
    static TABLE: OnceLock<[f32; 255]> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut table = [0.0; 255];
        for (byte, value) in table.iter_mut().enumerate() {
            *value = decode_continuous((byte as f64 + 0.5) / 255.0) as f32;
        }
        table
    })
}

fn decode_continuous(encoded: f64) -> f64 {
    if encoded <= 0.04045 {
        encoded / 12.92
    } else {
        ((encoded + 0.055) / 1.055).powf(2.4)
    }
}

/// Linear light of an sRGB-encoded byte.
pub(crate) fn decode(byte: u8) -> f32 {
    decoding()[usize::from(byte)]
}

/// The nearest sRGB-encoded byte of a linear value, clamped to `0..=1`: the
/// rounding the runtime's own encoding and `FrameImage` use.
pub(crate) fn encode(linear: f32) -> u8 {
    let linear = if linear.is_nan() { 0.0 } else { linear };
    // At most 255 thresholds lie below any value, so the count fits a byte.
    thresholds().partition_point(|threshold| *threshold <= linear) as u8
}

/// The nearest byte of a linear alpha in `0..=1`.
pub(crate) fn alpha(value: f32) -> u8 {
    (value.clamp(0.0, 1.0) * 255.0).round() as u8
}

#[cfg(test)]
mod tests;
