use std::path::{Path, PathBuf};
use std::process::Command;

use crate::render::temp_path;

// Salamander Grand Piano plays a release sample and a resonance sample for each key,
// so the 64 voices of sfizz are too few with the pedal down.
const POLYPHONY: &str = "256";
// The loudness of an export in LUFS: YouTube plays music at -14 LUFS; it turns louder uploads
// down, but quieter ones not up. A piece with a wide loudness range can stay below it (MAX_LIMIT_DB).
const LOUDNESS: f64 = -14.0;
// The limiter holds the samples below -1.5 dBFS, so the true peak stays near -1 dBTP.
const LIMIT: f64 = 0.841;
// The limiter takes at most this much from the loudest sample, so a sparse piece with a few
// loud attacks is not squashed (Daydream needs 5.3 dB).
const MAX_LIMIT_DB: f64 = 8.0;
// The limiter's release in ms. ffmpeg's 50 ms pumped on each chord of the fff ending of I Loved
// You (6.7 dB of limiting); 300 ms holds the level down smoothly (user's ear, 2026-11-30).
const LIMIT_RELEASE_MS: u32 = 300;
// ffmpeg gives this loudness for silence.
const SILENCE_LUFS: f64 = -70.0;
// The reverb: the Brahmssaal, a chamber music hall of the Detmold University of Music, measured
// with a dummy head in row 2 (CC BY 4.0; see assets/NOTICE.md). It is mixed in WET below the
// dry sound, and the tone is a little darker.
const ROOM_IR: &[u8] = include_bytes!("../assets/brahmssaal.wav");
// The line `// credit: ...` of an SFZ file names its samples, so that the export can print it.
pub fn sound_credit(sound: &Path) -> Option<String> {
    let text = String::from_utf8_lossy(&std::fs::read(sound).ok()?).into_owned();
    text.lines()
        .find_map(|l| l.trim().strip_prefix("// credit:"))
        .map(|c| c.trim().to_string())
}

pub const REVERB_CREDIT: &str = "Detmold Brahmssaal, Open Database of Spatial Room Impulse Responses at Detmold University of Music (CC BY 4.0)";
// The reverb is 11 LU below the dry sound (measured on Accurate-Salamander); 0.26, 6 LU below,
// was too heavy for that piano.
const WET: f64 = 0.15;
const TONE: &str = "treble=g=-2:f=3000";
const FFMPEG_HINT: &str = "Install ffmpeg and put it on the PATH, or set PNO_FFMPEG to its path";
// After the gain, the end is cut where no sample is above this level (-72 dBFS), plus a margin.
const SILENT: f64 = 8.0;
const MARGIN_SECONDS: f64 = 0.05;

fn program(env: &str, name: &str) -> PathBuf {
    std::env::var_os(env).map_or_else(|| PathBuf::from(name), PathBuf::from)
}

fn run(cmd: &mut Command, name: &str, hint: &str) -> Result<(), String> {
    let out = cmd
        .output()
        .map_err(|e| format!("cannot start {name}: {e}. {hint}"))?;
    if out.status.success() {
        return Ok(());
    }
    let err = String::from_utf8_lossy(&out.stderr);
    let msg = String::from_utf8_lossy(&out.stdout);
    Err(format!(
        "{name} failed ({}): {}",
        out.status,
        if err.trim().is_empty() {
            msg.trim()
        } else {
            err.trim()
        }
    ))
}

// Plays the MIDI file with an SFZ instrument through sfizz, then converts the WAV with ffmpeg
// if the output is not a WAV file.
pub fn render(midi: &[u8], sound: &Path, reverb: bool, out: &Path) -> Result<(), String> {
    let is_sfz = sound
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("sfz"));
    if !is_sfz {
        return Err(format!(
            "{} is not an SFZ instrument (.sfz); sfizz plays only SFZ",
            sound.display()
        ));
    }
    if !sound.is_file() {
        return Err(format!("there is no file {}", sound.display()));
    }
    let is_wav = out
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("wav"));
    let mid = temp_path("mid");
    let wav = if is_wav {
        out.to_path_buf()
    } else {
        temp_path("wav")
    };
    let ir = reverb.then(|| temp_path("room.wav"));
    let result = std::fs::write(&mid, midi)
        .and_then(|()| ir.as_ref().map_or(Ok(()), |p| std::fs::write(p, ROOM_IR)))
        .map_err(|e| format!("cannot write a temporary file: {e}"))
        .and_then(|()| {
            run(
                Command::new(program("PNO_SFIZZ", "sfizz_render"))
                    .arg("--sfz")
                    .arg(sound)
                    .arg("--midi")
                    .arg(&mid)
                    .arg("--wav")
                    .arg(&wav)
                    .args(["--polyphony", POLYPHONY, "--use-eot"]),
                "sfizz_render",
                "Install sfizz (https://sfz.tools/sfizz) and put sfizz_render on the PATH, or set PNO_SFIZZ to its path",
            )
        })
        .and_then(|()| level(&wav, ir.as_deref()))
        .and_then(|gain| trim(&wav, silent_after(gain)))
        .and_then(|()| {
            if is_wav {
                return Ok(());
            }
            run(
                crate::video::ffmpeg()
                    .arg("-i")
                    .arg(&wav)
                    .args(encoder_quality(out))
                    .arg(out),
                "ffmpeg",
                FFMPEG_HINT,
            )
        });
    let _ = std::fs::remove_file(&mid);
    if let Some(p) = &ir {
        let _ = std::fs::remove_file(p);
    }
    if !is_wav {
        let _ = std::fs::remove_file(&wav);
    }
    result
}

// sfizz writes the level of the samples; Salamander is recorded with much headroom.
// The gain brings the piece to LOUDNESS, and a limiter takes the few attacks above LIMIT.
// A gain to the loudest sample instead left piano pieces at -18 to -21 LUFS.
// With the reverb, it comes first, so that the loudness counts it.
// It returns the gain in dB.
fn level(wav: &Path, ir: Option<&Path>) -> Result<f64, String> {
    let rate = match ir {
        Some(_) => Some(wav_rate(wav)?),
        None => None,
    };
    let with_inputs = |cmd: &mut Command| {
        cmd.arg("-i").arg(wav);
        if let Some(ir) = ir {
            cmd.arg("-i").arg(ir);
        }
    };
    let mut measure = Command::new(program("PNO_FFMPEG", "ffmpeg"));
    measure.args(["-hide_banner", "-nostats"]);
    with_inputs(&mut measure);
    let measured = measure
        .arg("-filter_complex")
        .arg(graph(rate, "ebur128=framelog=quiet:peak=sample"))
        .args(["-map", "[out]", "-f", "null", "-"])
        .output()
        .map_err(|e| format!("cannot start ffmpeg: {e}. {FFMPEG_HINT}"))?;
    let log = String::from_utf8_lossy(&measured.stderr);
    let summary = (
        measured.status.success(),
        summary_value(&log, "I:", "LUFS"),
        summary_value(&log, "Peak:", "dBFS"),
    );
    let (true, Some(loudness), Some(peak)) = summary else {
        return Err(format!(
            "ffmpeg cannot measure the loudness of {}: {}",
            wav.display(),
            log.trim()
        ));
    };
    if loudness <= SILENCE_LUFS {
        return Ok(0.0);
    }
    let to_limit = 20.0 * LIMIT.log10() - peak;
    let gain = (LOUDNESS - loudness).min(to_limit + MAX_LIMIT_DB);
    let leveled = temp_path("level.wav");
    let mut apply = crate::video::ffmpeg();
    with_inputs(&mut apply);
    apply
        .arg("-filter_complex")
        .arg(graph(
            rate,
            &format!(
                "volume={gain:.2}dB,alimiter=limit={LIMIT}:level=false:latency=true:release={LIMIT_RELEASE_MS},\
                 aresample=osf=s16:dither_method=triangular"
            ),
        ))
        .args(["-map", "[out]", "-c:a", "pcm_s16le"])
        .arg(&leveled);
    let result = run(&mut apply, "ffmpeg", FFMPEG_HINT).and_then(|()| {
        std::fs::copy(&leveled, wav)
            .map(|_| gain)
            .map_err(|e| format!("cannot write {}: {e}", wav.display()))
    });
    let _ = std::fs::remove_file(&leveled);
    result
}

// The filter graph from input 0 to `[out]`, ending with `last`. With the sample rate of the
// audio, input 1 is the impulse response of the room, convolved and mixed in WET below the dry
// sound. The measured response starts with the 36 ms the sound takes to reach the microphone;
// that silence is cut, else the direct sound comes again as an echo.
fn graph(room_rate: Option<u32>, last: &str) -> String {
    match room_rate {
        None => format!("[0:a]{last}[out]"),
        Some(rate) => format!(
            "[1:a]silenceremove=start_periods=1:start_threshold=-40dB:detection=peak,\
             aresample={rate},aformat=channel_layouts=stereo[ir];\
             [0:a]asplit[dry][send];[send][ir]afir=irnorm=2:gtype=none[wet];\
             [dry][wet]amix=inputs=2:weights='1 {WET}':normalize=0,{TONE},{last}[out]"
        ),
    }
}

fn wav_rate(wav: &Path) -> Result<u32, String> {
    let bytes = std::fs::read(wav).map_err(|e| format!("cannot read {}: {e}", wav.display()))?;
    pcm16_data(&bytes)
        .map(|pcm| pcm.rate)
        .ok_or_else(|| format!("{} is not 16-bit PCM WAV", wav.display()))
}

// ffmpeg's default for MP3 and Ogg is about 128 kb/s, which is audibly lossy on piano; these are
// the encoders' high-quality VBR settings (about 245 kb/s for MP3, 256 kb/s for Vorbis).
fn encoder_quality(out: &Path) -> &'static [&'static str] {
    let ext = out
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase());
    match ext.as_deref() {
        Some("mp3") => &["-q:a", "0"],
        Some("ogg") => &["-q:a", "8"],
        _ => &[],
    }
}

// A value of the summary that ffmpeg's ebur128 filter prints, such as "I: -21.3 LUFS".
fn summary_value(log: &str, label: &str, unit: &str) -> Option<f64> {
    log.lines().rev().find_map(|line| {
        line.trim()
            .strip_prefix(label)?
            .trim()
            .strip_suffix(unit)?
            .trim()
            .parse()
            .ok()
    })
}

// sfizz rounds its 16-bit output down, so its silence is -1, which the gain raises: a sample
// within one raised step of silence, and the dither above it, is not sound.
fn silent_after(gain_db: f64) -> u16 {
    SILENT.max(10f64.powf(gain_db / 20.0).ceil() + 1.0) as u16
}

// The silence at the end, where no sample is above `silent`, is cut.
fn trim(wav: &Path, silent: u16) -> Result<(), String> {
    let cannot = |e: std::io::Error| format!("cannot change {}: {e}", wav.display());
    let mut bytes = std::fs::read(wav).map_err(cannot)?;
    let Some(pcm) = pcm16_data(&bytes) else {
        return Err(format!("{} is not 16-bit PCM WAV", wav.display()));
    };
    let end = (pcm.start + pcm.len).min(bytes.len());
    let data_is_last = end == bytes.len();
    if data_is_last && pcm.frame > 0 {
        let sound = bytes[pcm.start..end]
            .chunks_exact(2)
            .rposition(|c| i16::from_le_bytes([c[0], c[1]]).unsigned_abs() > silent);
        let margin = (f64::from(pcm.rate) * MARGIN_SECONDS).floor() as usize * pcm.frame;
        let keep = sound.map_or(0, |i| (i * 2 / pcm.frame + 1) * pcm.frame) + margin;
        let keep = keep.min(end - pcm.start);
        bytes.truncate(pcm.start + keep);
        let too_large = |_| format!("{} is too large for WAV", wav.display());
        let riff = u32::try_from(bytes.len() - 8).map_err(too_large)?;
        let data_len = u32::try_from(keep).map_err(too_large)?;
        bytes[4..8].copy_from_slice(&riff.to_le_bytes());
        bytes[pcm.start - 4..pcm.start].copy_from_slice(&data_len.to_le_bytes());
    }
    std::fs::write(wav, bytes).map_err(cannot)
}

struct Pcm {
    start: usize,
    len: usize,
    // Bytes of one sample of all channels.
    frame: usize,
    rate: u32,
}

// The data chunk, if the format chunk is 16-bit PCM.
fn pcm16_data(b: &[u8]) -> Option<Pcm> {
    if b.get(..4)? != b"RIFF" || b.get(8..12)? != b"WAVE" {
        return None;
    }
    let mut i = 12;
    let mut format: Option<(u32, usize)> = None;
    let u16_at = |at: usize| -> Option<u16> {
        Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
    };
    while i + 8 <= b.len() {
        let id = &b[i..i + 4];
        let len = u32::from_le_bytes(b[i + 4..i + 8].try_into().ok()?) as usize;
        let body = i + 8;
        if id == b"fmt " {
            let pcm16 = u16_at(body)? == 1 && u16_at(body + 14)? == 16;
            let rate = u32::from_le_bytes(b.get(body + 4..body + 8)?.try_into().ok()?);
            format = pcm16.then_some((rate, usize::from(u16_at(body + 12)?)));
        }
        if id == b"data" {
            let (rate, frame) = format?;
            return Some(Pcm {
                start: body,
                len,
                frame,
                rate,
            });
        }
        i = body.checked_add(len)?.checked_add(len % 2)?;
    }
    None
}
