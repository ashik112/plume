//! MP4 output. Plume draws the frames; ffmpeg, a separate program, turns them into H.264 video.
//! Nothing else in Plume needs it: without ffmpeg every other output still works, and asking for
//! an .mp4 says how to get it.

use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};

/// The sound files `audio=` takes. Playlists and network addresses are not among them.
const SOUNDS: [&str; 7] = ["mp3", "wav", "m4a", "aac", "ogg", "opus", "flac"];

/// The ffmpeg to use: `PLUME_FFMPEG` if it is set, otherwise the one on the PATH.
pub fn find() -> Result<OsString, String> {
    let set = std::env::var_os("PLUME_FFMPEG").filter(|p| !p.is_empty());
    let exe = set.clone().unwrap_or_else(|| "ffmpeg".into());
    let works = Command::new(&exe).arg("-version").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success());
    if works {
        return Ok(exe);
    }
    if set.is_some() {
        return Err(format!("PLUME_FFMPEG is set to {}, which does not run as ffmpeg", exe.to_string_lossy()));
    }
    let get = if cfg!(windows) {
        "winget install Gyan.FFmpeg (then open a new terminal)"
    } else if cfg!(target_os = "macos") {
        "brew install ffmpeg"
    } else {
        "sudo apt install ffmpeg, or your system's package manager"
    };
    Err(format!("an .mp4 needs ffmpeg, which was not found. Install it: {}; or set PLUME_FFMPEG to its path. Without it, --out f.gif or f.apng makes the same animation", get))
}

/// The sound file, checked: a file on this computer, of a kind ffmpeg reads as plain sound.
pub fn sound(file: &str, base: &Path) -> Result<PathBuf, String> {
    let p = base.join(file);
    let e = p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    if !SOUNDS.contains(&e.as_str()) {
        return Err(format!("audio: {} is not a sound file Plume takes (.{})", file, SOUNDS.join(", .")));
    }
    if !p.is_file() {
        return Err(format!("audio: cannot find {}", p.display()));
    }
    Ok(p)
}

/// `file:` keeps ffmpeg from reading a path as an option or a network address.
fn file_arg(p: &Path) -> OsString {
    let mut a = OsString::from("file:");
    a.push(p);
    a
}

/// A video being written: frames go in one at a time, so a long video never sits in memory.
pub struct Encoder {
    child: Child,
    stdin: Option<ChildStdin>,
    errors: Option<std::thread::JoinHandle<String>>,
    part: PathBuf,
    dest: PathBuf,
    w: usize,
    h: usize,
    line: Vec<u8>,
}

impl Encoder {
    /// Starts ffmpeg on frames of `w` x `h` pixels at `fps`, `frames` of them. The video is written
    /// beside `dest` and moved there once it is whole.
    pub fn start(ffmpeg: &OsString, dest: &Path, w: usize, h: usize, fps: f64, frames: usize, audio: Option<&Path>) -> Result<Encoder, String> {
        let name = dest.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let part = dest.with_file_name(format!("{}.{}.part", name, std::process::id()));
        // H.264 as every player takes it holds one colour sample for each 2 x 2 pixels, so both
        // sides must be even: an odd one gets its last row or column twice.
        let (ew, eh) = (w + w % 2, h + h % 2);
        let mut c = Command::new(ffmpeg);
        c.args(["-hide_banner", "-loglevel", "error", "-nostats", "-y"]);
        c.args(["-f", "rawvideo", "-pix_fmt", "rgba", "-video_size", &format!("{}x{}", ew, eh), "-framerate", &fps.to_string(), "-i", "pipe:0"]);
        if let Some(a) = audio {
            c.args(["-protocol_whitelist", "file", "-i"]).arg(file_arg(a));
            c.args(["-map", "0:v:0", "-map", "1:a:0", "-c:a", "aac", "-b:a", "192k"]);
        }
        c.args(["-vf", "scale=out_color_matrix=bt709:out_range=limited:flags=bicubic+accurate_rnd+full_chroma_int,format=yuv420p"]);
        c.args(["-c:v", "libx264", "-preset", "medium", "-crf", "16"]);
        c.args(["-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709", "-color_range", "tv"]);
        // The picture sets the length: longer sound is cut, shorter sound ends in silence.
        c.args(["-t", &format!("{:.6}", frames as f64 / fps), "-movflags", "+faststart", "-f", "mp4"]);
        c.arg(file_arg(&part));
        c.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped());
        let mut child = c.spawn().map_err(|e| format!("cannot start ffmpeg: {}", e))?;
        let stdin = child.stdin.take();
        // Read as it comes: a full error pipe would stop ffmpeg, and Plume with it.
        let errors = child.stderr.take().map(|mut e| {
            std::thread::spawn(move || {
                let mut b = Vec::new();
                let _ = e.read_to_end(&mut b);
                String::from_utf8_lossy(&b).into_owned()
            })
        });
        Ok(Encoder { child, stdin, errors, part, dest: dest.to_path_buf(), w, h, line: Vec::new() })
    }

    /// Adds one RGBA frame.
    pub fn push(&mut self, rgba: &[u8]) -> Result<(), String> {
        let ok = match self.stdin.as_mut() {
            None => false,
            Some(to) if self.w % 2 == 0 && self.h % 2 == 0 => to.write_all(rgba).is_ok(),
            Some(to) => {
                let row = self.w * 4;
                self.line.clear();
                for y in (0..self.h).chain((self.h % 2 == 1).then_some(self.h - 1)) {
                    let r = &rgba[y * row..(y + 1) * row];
                    self.line.extend_from_slice(r);
                    if self.w % 2 == 1 {
                        self.line.extend_from_slice(&r[row - 4..]);
                    }
                }
                to.write_all(&self.line).is_ok()
            }
        };
        if ok {
            Ok(())
        } else {
            Err(self.why())
        }
    }

    /// Ends the video and moves it into place.
    pub fn finish(mut self) -> Result<(), String> {
        drop(self.stdin.take());
        if !self.child.wait().is_ok_and(|s| s.success()) {
            return Err(self.why());
        }
        std::fs::rename(&self.part, &self.dest).map_err(|e| format!("cannot write {}: {}", self.dest.display(), e))
    }

    /// What ffmpeg said when it stopped.
    fn why(&mut self) -> String {
        drop(self.stdin.take());
        let _ = self.child.wait();
        let said = self.errors.take().and_then(|t| t.join().ok()).unwrap_or_default();
        let lines: Vec<&str> = said.lines().map(|l| l.trim()).filter(|l| !l.is_empty()).take(4).collect();
        format!("ffmpeg could not write {}: {}", self.dest.display(), if lines.is_empty() { "it stopped without saying why".to_string() } else { lines.join("; ") })
    }
}

impl Drop for Encoder {
    /// A video that was not finished leaves nothing running and no file behind.
    fn drop(&mut self) {
        drop(self.stdin.take());
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        let _ = std::fs::remove_file(&self.part);
    }
}
