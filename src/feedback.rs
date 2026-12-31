//! Tells the user that a capture worked: a camera sound and a notification.

use std::thread::JoinHandle;

/// Two short clicks, like the mirror of a camera. A WAV file with 16 bits, mono.
fn shutter() -> Vec<u8> {
    const RATE: u32 = 44_100;
    let mut noise = 0x2545_F491_u32;
    let mut low = 0.0;
    let samples: Vec<i16> = (0..RATE / 5)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            noise ^= noise << 13;
            noise ^= noise >> 17;
            noise ^= noise << 5;
            // Without the highest tones it doesn't hiss
            low += ((noise as f32 / u32::MAX as f32 * 2.0 - 1.0) - low) * 0.35;
            let click = |start: f32, loud: f32| if t < start { 0.0 } else { loud * (-(t - start) * 90.0).exp() };
            (low * (click(0.0, 0.7) + click(0.075, 0.9)) * 22_000.0) as i16
        })
        .collect();
    let size = samples.len() as u32 * 2;
    let mut out = Vec::with_capacity(size as usize + 44);
    out.extend(b"RIFF");
    out.extend((size + 36).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend([1u16, 1].map(u16::to_le_bytes).concat());
    out.extend([RATE, RATE * 2].map(u32::to_le_bytes).concat());
    out.extend([2u16, 16].map(u16::to_le_bytes).concat());
    out.extend(b"data");
    out.extend(size.to_le_bytes());
    out.extend(samples.iter().flat_map(|s| s.to_le_bytes()));
    out
}

/// Plays in the background. Wait for it before the process ends.
pub fn sound() -> JoinHandle<()> {
    std::thread::spawn(|| crate::platform::play(&shutter()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sound_is_a_valid_file() {
        let s = shutter();
        assert_eq!(u32::from_le_bytes(s[4..8].try_into().unwrap()) as usize, s.len() - 8);
        assert_eq!(u32::from_le_bytes(s[40..44].try_into().unwrap()) as usize, s.len() - 44);
        let loudest = s[44..].chunks(2).map(|b| i16::from_le_bytes([b[0], b[1]]).unsigned_abs()).max().unwrap();
        assert!((3_000..32_000).contains(&loudest), "{loudest}");
        if let Ok(out) = std::env::var("SCREENSHOTTAKER_TEST_OUT") {
            std::fs::write(format!("{out}/shutter.wav"), s).unwrap();
        }
    }
}
