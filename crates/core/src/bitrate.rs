//! The bitrates the encoder's ladder spans, for anything that must reason about how much a viewer-second can weigh.
//!
//! These are the *configured ceilings* of the lowest and highest rendition, video plus audio, in kilobits per second.
//! The worker's ladder is the source; a test there holds these to it, so changing one without the other fails.

/// 144p: 200 kbps of video and 48 of audio.
pub const LOWEST_RENDITION_KBPS: u32 = 248;
/// 720p: 2800 kbps of video and 128 of audio.
pub const HIGHEST_RENDITION_KBPS: u32 = 2928;

/// Bytes in `seconds` of a stream at `kbps`, as a ceiling: 1 kbps is 125 bytes a second. Saturates rather than wraps.
pub fn bytes_at(seconds: i64, kbps: u32) -> i64 {
    let bytes = i128::from(seconds.max(0)) * i128::from(kbps) * 125;
    i64::try_from(bytes).unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kilobit_a_second_is_125_bytes_a_second() {
        assert_eq!(bytes_at(1, 8), 1000);
        assert_eq!(bytes_at(3600, LOWEST_RENDITION_KBPS), 111_600_000);
        assert_eq!(bytes_at(0, HIGHEST_RENDITION_KBPS), 0);
        assert_eq!(bytes_at(-5, HIGHEST_RENDITION_KBPS), 0);
        assert_eq!(bytes_at(i64::MAX, HIGHEST_RENDITION_KBPS), i64::MAX);
    }
}
