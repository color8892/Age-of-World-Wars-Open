//! Bounded decoded stereo PCM. No device, World, simulation RNG or filesystem writes.
use std::io::Cursor;

pub const RATE: u32 = 44_100;
const MAX_SAMPLES: usize = 44_100 * 2 * 60 * 12; // at most twelve minutes/track

#[derive(Clone, Debug)]
pub struct Clip {
    pub samples: Vec<f32>,
}

fn stereo_resample(input: &[f32], channels: usize, rate: u32) -> Result<Clip, String> {
    if !(1..=2).contains(&channels) || !(8_000..=192_000).contains(&rate) || input.is_empty() || !input.len().is_multiple_of(channels) {
        return Err("unsupported/empty audio channel layout or sample rate".into());
    }
    let frames = input.len() / channels;
    let output_frames = frames.checked_mul(RATE as usize).ok_or("audio length overflow")? / rate as usize;
    if output_frames == 0 || output_frames > MAX_SAMPLES / 2 {
        return Err("decoded audio exceeds duration limit".into());
    }
    let mut samples = Vec::with_capacity(output_frames * 2);
    for frame in 0..output_frames {
        let at = frame as f64 * rate as f64 / RATE as f64;
        let a = aoww_types::cast::f64_to_usize(at.floor()).min(frames - 1);
        let b = (a + 1).min(frames - 1);
        let fraction = aoww_types::cast::f64_to_f32(at - a as f64);
        for channel in 0..2 {
            let channel = channel.min(channels - 1);
            let x = input.get(a * channels + channel).copied().unwrap_or(0.0);
            let y = input.get(b * channels + channel).copied().unwrap_or(0.0);
            samples.push(x + (y - x) * fraction);
        }
    }
    Ok(Clip { samples })
}

pub fn decode(bytes: &[u8]) -> Result<Clip, String> {
    if bytes.starts_with(b"OggS") {
        let mut reader = lewton::inside_ogg::OggStreamReader::new(Cursor::new(bytes)).map_err(|e| format!("Vorbis header: {e}"))?;
        let channels = reader.ident_hdr.audio_channels as usize;
        let rate = reader.ident_hdr.audio_sample_rate;
        if !(1..=2).contains(&channels) {
            return Err("Vorbis must be mono or stereo".into());
        }
        let mut input = Vec::new();
        while let Some(packet) = reader.read_dec_packet_itl().map_err(|e| format!("Vorbis decode: {e}"))? {
            if input.len().saturating_add(packet.len()) > MAX_SAMPLES {
                return Err("Vorbis exceeds decode limit".into());
            }
            input.extend(packet.into_iter().map(|v| v as f32 / 32768.0));
        }
        return stereo_resample(&input, channels, rate);
    }
    decode_wav(bytes)
}

pub fn decode_wav(bytes: &[u8]) -> Result<Clip, String> {
    let (Some(b"RIFF"), Some(b"WAVE")) = (bytes.get(..4), bytes.get(8..12)) else {
        return Err("expected Ogg Vorbis or RIFF WAVE".into());
    };
    let u16_at = |p: usize| bytes.get(p..p + 2).and_then(|b| <[u8; 2]>::try_from(b).ok()).map_or(0, u16::from_le_bytes);
    let u32_at = |p: usize| bytes.get(p..p + 4).and_then(|b| <[u8; 4]>::try_from(b).ok()).map_or(0, u32::from_le_bytes);
    let end = (u32_at(4) as usize).checked_add(8).ok_or("WAV size overflow")?;
    if end > bytes.len() {
        return Err("truncated RIFF".into());
    }
    let mut at = 12usize;
    let mut format = None;
    let mut data = None;
    while at.checked_add(8).is_some_and(|n| n <= end) {
        let size = u32_at(at + 4) as usize;
        let start = at + 8;
        let stop = start.checked_add(size).filter(|&n| n <= end).ok_or("truncated WAV chunk")?;
        match bytes.get(at..at + 4) {
            Some(b"fmt ") => {
                if size < 16 {
                    return Err("short WAV fmt".into());
                }
                format = Some((u16_at(start), u16_at(start + 2), u32_at(start + 4), u16_at(start + 12), u16_at(start + 14)));
            }
            Some(b"data") => data = bytes.get(start..stop),
            _ => {}
        }
        at = stop.checked_add(size % 2).ok_or("WAV chunk overflow")?;
    }
    let (kind, channels, rate, align, bits) = format.ok_or("WAV missing fmt")?;
    let data = data.ok_or("WAV missing data")?;
    if kind != 1
        || !(1..=2).contains(&channels)
        || ![16, 24].contains(&bits)
        || align != channels * (bits / 8)
        || !data.len().is_multiple_of(align as usize)
    {
        return Err("WAV supports PCM16/24 mono/stereo with consistent block alignment".into());
    }
    let width = (bits / 8) as usize;
    if data.len() / width > MAX_SAMPLES {
        return Err("WAV exceeds decode limit".into());
    }
    let input: Vec<f32> = data
        .chunks_exact(width)
        .map(|b| match *b {
            [low, high] => i16::from_le_bytes([low, high]) as f32 / 32768.0,
            [low, mid, high] => {
                let raw = (low as i32) | ((mid as i32) << 8) | ((high as i32) << 16);
                ((raw << 8) >> 8) as f32 / 8_388_608.0
            }
            _ => 0.0,
        })
        .collect();
    stereo_resample(&input, channels as usize, rate)
}

#[cfg(test)]
pub(super) fn test_wav(bits: u16, channels: u16, raw: &[u8]) -> Vec<u8> {
    let mut b = b"RIFF".to_vec();
    b.extend((36 + raw.len() as u32).to_le_bytes());
    b.extend(b"WAVEfmt ");
    b.extend(16u32.to_le_bytes());
    b.extend(1u16.to_le_bytes());
    b.extend(channels.to_le_bytes());
    b.extend(RATE.to_le_bytes());
    b.extend((RATE * channels as u32 * (bits / 8) as u32).to_le_bytes());
    b.extend((channels * (bits / 8)).to_le_bytes());
    b.extend(bits.to_le_bytes());
    b.extend(b"data");
    b.extend((raw.len() as u32).to_le_bytes());
    b.extend(raw);
    b
}
#[cfg(test)]
#[path = "audio_decode_unit_tests.rs"]
mod tests;
