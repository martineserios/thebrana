//! Audio transcription via whisper.cpp (whisper-cli binary)
//!
//! Shells out to whisper-cli for fast CPU inference.
//! Handles format conversion via ffmpeg when needed.

use anyhow::{bail, Context, Result};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Which whisper model to use: a named ggml model, or a path to a ggml `.bin` file.
#[derive(Clone, Debug)]
pub enum ModelSize {
    Tiny,
    Base,
    Small,
    Medium,
    LargeV3,
    LargeV3Turbo,
    File(PathBuf),
}

impl ModelSize {
    /// ggml filename for named models; `None` for a user-supplied file.
    fn ggml_filename(&self) -> Option<&str> {
        match self {
            ModelSize::Tiny => Some("ggml-tiny.bin"),
            ModelSize::Base => Some("ggml-base.bin"),
            ModelSize::Small => Some("ggml-small.bin"),
            ModelSize::Medium => Some("ggml-medium.bin"),
            ModelSize::LargeV3 => Some("ggml-large-v3.bin"),
            ModelSize::LargeV3Turbo => Some("ggml-large-v3-turbo.bin"),
            ModelSize::File(_) => None,
        }
    }

    fn download_url(&self) -> Option<String> {
        self.ggml_filename().map(|f| {
            format!("https://huggingface.co/ggerganov/whisper.cpp/resolve/main/{f}")
        })
    }
}

impl std::str::FromStr for ModelSize {
    type Err = anyhow::Error;
    fn from_str(s: &str) -> Result<Self> {
        match s.to_lowercase().as_str() {
            "tiny" => Ok(ModelSize::Tiny),
            "base" => Ok(ModelSize::Base),
            "small" => Ok(ModelSize::Small),
            "medium" => Ok(ModelSize::Medium),
            "large" | "large-v3" => Ok(ModelSize::LargeV3),
            "turbo" | "large-v3-turbo" => Ok(ModelSize::LargeV3Turbo),
            _ if s.contains('/') || s.to_lowercase().ends_with(".bin") => {
                Ok(ModelSize::File(PathBuf::from(s)))
            }
            _ => bail!(
                "unknown model: {s}. Use: tiny, base, small, medium, large-v3, \
                 large-v3-turbo, or a path to a ggml .bin file"
            ),
        }
    }
}

/// Get the model file path, downloading if needed.
/// A `File` model must already exist. Named models check the .brana-files.json
/// manifest first, then ~/.cache/whisper-models, then HuggingFace.
fn ensure_model(size: &ModelSize) -> Result<PathBuf> {
    let (filename, url) = match (size, size.ggml_filename(), size.download_url()) {
        (ModelSize::File(path), _, _) => {
            if path.is_file() {
                return Ok(path.clone());
            }
            bail!("model file not found: {}", path.display());
        }
        (_, Some(f), Some(u)) => (f, u),
        _ => unreachable!("named models always have a filename and url"),
    };

    if let Some(path) = try_manifest_model(filename) {
        return Ok(path);
    }

    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    let dir = PathBuf::from(home).join(".cache").join("whisper-models");
    std::fs::create_dir_all(&dir)?;

    let model_path = dir.join(filename);
    if model_path.exists() && std::fs::metadata(&model_path).map(|m| m.len() > 1000).unwrap_or(false) {
        return Ok(model_path);
    }

    eprintln!("Downloading {filename}...");
    // --fail: an HTTP error must not leave an HTML error page behind as the "model".
    let status = Command::new("curl")
        .args(["-L", "--fail", "-o"])
        .arg(&model_path)
        .arg(&url)
        .status()
        .context("curl not found — install curl or manually download model")?;
    if !status.success() {
        let _ = std::fs::remove_file(&model_path);
        bail!("failed to download model from {url}");
    }
    Ok(model_path)
}

fn try_manifest_model(model_name: &str) -> Option<PathBuf> {
    use crate::files;
    use crate::util::find_project_root;

    let root = find_project_root()?;
    let manifest = files::Manifest::load(&root).ok()?;
    for (_name, entry) in &manifest.files {
        if entry.path.contains(model_name) {
            let full_path = if Path::new(&entry.path).is_absolute() {
                PathBuf::from(&entry.path)
            } else {
                root.join(&entry.path)
            };

            if full_path.exists() {
                if let Ok(hash) = files::file_sha256(&full_path) {
                    if hash == entry.sha256 {
                        eprintln!("Using manifest-tracked model: {}", entry.path);
                        return Some(full_path);
                    }
                }
            } else if let Some(url) = &entry.url {
                eprintln!("Downloading tracked model: {}", entry.path);
                if files::download_file(url, &full_path).is_ok() {
                    if let Ok(hash) = files::file_sha256(&full_path) {
                        if hash == entry.sha256 {
                            return Some(full_path);
                        }
                    }
                }
            }
        }
    }
    None
}

/// Convert audio to WAV 16kHz mono if needed (whisper-cli needs wav for some formats).
fn ensure_wav(path: &Path) -> Result<PathBuf> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");

    // whisper-cli handles wav, mp3, and ogg/vorbis natively
    // But Opus-in-ogg and m4a need conversion
    match ext.to_lowercase().as_str() {
        "wav" | "mp3" => Ok(path.to_path_buf()),
        _ => {
            // Convert to wav via ffmpeg
            let tmp = std::env::temp_dir().join("brana-transcribe.wav");
            let status = Command::new("ffmpeg")
                .args([
                    "-i",
                    path.to_str().ok_or_else(|| anyhow::anyhow!("invalid path"))?,
                    "-ar", "16000",
                    "-ac", "1",
                    "-c:a", "pcm_s16le",
                    "-y",
                    "-v", "error",
                ])
                .arg(&tmp)
                .status()
                .context("ffmpeg not found — install ffmpeg for this audio format")?;
            if !status.success() {
                bail!("ffmpeg conversion failed");
            }
            Ok(tmp)
        }
    }
}

/// Transcribe an audio file to text.
pub fn transcribe(audio_path: &Path, model_size: &ModelSize) -> Result<String> {
    // 1. Check whisper-cli is available
    let whisper = which_whisper_cli()?;

    // 2. Ensure model is downloaded
    let model_path = ensure_model(model_size)?;

    // 3. Convert audio if needed
    eprintln!("Preparing audio...");
    let wav_path = ensure_wav(audio_path)?;

    // 4. Run whisper-cli
    eprintln!("Transcribing...");
    let output = Command::new(&whisper)
        .env("LD_LIBRARY_PATH", whisper_ld_library_path())
        .args([
            "-m",
            model_path.to_str().unwrap(),
            "-f",
            wav_path.to_str().unwrap(),
            "--no-timestamps",
            "-t", "4",
            "-l", "auto",
            "--print-special", "false",
            "-otxt",         // output as text
            "-of", "/dev/stdout", // to stdout
        ])
        .output()
        .context("failed to run whisper-cli")?;

    // Clean up temp file
    if wav_path != audio_path {
        let _ = std::fs::remove_file(&wav_path);
    }

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!("whisper-cli failed: {stderr}");
    }

    // whisper-cli outputs to stderr (model info) and stdout (text)
    // With -otxt -of /dev/stdout, text goes to the output file
    // But let's try parsing stdout first
    let text = String::from_utf8_lossy(&output.stdout)
        .replace("[_EOT_]", "")
        .trim()
        .to_string();

    if text.is_empty() {
        // whisper-cli might have written to stderr with the text mixed in
        let stderr = String::from_utf8_lossy(&output.stderr);
        // Extract text lines (lines not starting with whisper_ or system_info or main:)
        let text: String = stderr
            .lines()
            .filter(|l| {
                !l.starts_with("whisper_")
                    && !l.starts_with("system_info")
                    && !l.starts_with("main:")
                    && !l.is_empty()
                    && !l.starts_with("error:")
            })
            .collect::<Vec<_>>()
            .join(" ")
            .replace("[_EOT_]", "")
            .trim()
            .to_string();
        Ok(text)
    } else {
        Ok(text)
    }
}

/// Build LD_LIBRARY_PATH that includes ~/.local/lib for libwhisper.so.1.
/// Prepends to any existing LD_LIBRARY_PATH so the caller's env is preserved.
fn whisper_ld_library_path() -> String {
    let home = std::env::var("HOME").unwrap_or_default();
    let existing = std::env::var("LD_LIBRARY_PATH").ok();
    whisper_ld_library_path_from(&home, existing.as_deref())
}

fn whisper_ld_library_path_from(home: &str, existing_ld: Option<&str>) -> String {
    let local_lib = format!("{home}/.local/lib");
    match existing_ld {
        Some(e) if !e.is_empty() => format!("{local_lib}:{e}"),
        _ => local_lib,
    }
}

fn which_whisper_cli() -> Result<PathBuf> {
    // Check common locations
    for name in ["whisper-cli", "whisper"] {
        if let Ok(output) = Command::new("which").arg(name).output() {
            if output.status.success() {
                let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
                return Ok(PathBuf::from(path));
            }
        }
    }

    // Check ~/.local/bin explicitly
    let local_bin = PathBuf::from(std::env::var("HOME").unwrap_or_default())
        .join(".local/bin/whisper-cli");
    if local_bin.exists() {
        return Ok(local_bin);
    }

    bail!(
        "whisper-cli not found. Install it:\n\
         \n\
         # Build from source:\n\
         git clone https://github.com/ggerganov/whisper.cpp\n\
         cd whisper.cpp && cmake -B build && cmake --build build\n\
         cp build/bin/whisper-cli ~/.local/bin/"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ld_library_path_standalone() {
        let result = whisper_ld_library_path_from("/home/user", None);
        assert_eq!(result, "/home/user/.local/lib");
    }

    #[test]
    fn test_ld_library_path_standalone_empty_existing() {
        let result = whisper_ld_library_path_from("/home/user", Some(""));
        assert_eq!(result, "/home/user/.local/lib");
    }

    #[test]
    fn test_ld_library_path_prepends_existing() {
        let result = whisper_ld_library_path_from("/home/user", Some("/usr/lib:/other/lib"));
        assert_eq!(result, "/home/user/.local/lib:/usr/lib:/other/lib");
    }

    #[test]
    fn test_parse_named_models() {
        for (name, file) in [
            ("tiny", "ggml-tiny.bin"),
            ("base", "ggml-base.bin"),
            ("small", "ggml-small.bin"),
            ("medium", "ggml-medium.bin"),
            ("large-v3", "ggml-large-v3.bin"),
            ("large-v3-turbo", "ggml-large-v3-turbo.bin"),
        ] {
            let m: ModelSize = name.parse().unwrap();
            assert_eq!(m.ggml_filename(), Some(file), "{name}");
        }
    }

    #[test]
    fn test_parse_aliases_and_case() {
        let turbo: ModelSize = "Turbo".parse().unwrap();
        assert_eq!(turbo.ggml_filename(), Some("ggml-large-v3-turbo.bin"));
        let large: ModelSize = "LARGE".parse().unwrap();
        assert_eq!(large.ggml_filename(), Some("ggml-large-v3.bin"));
    }

    #[test]
    fn test_parse_path_to_ggml_file() {
        for s in ["./models/ggml-custom.bin", "/abs/ggml-x.bin", "my-model.bin"] {
            let m: ModelSize = s.parse().unwrap();
            assert!(matches!(m, ModelSize::File(ref p) if p == Path::new(s)), "{s}");
            assert_eq!(m.ggml_filename(), None);
        }
    }

    #[test]
    fn test_parse_unknown_lists_choices() {
        let err = "huge".parse::<ModelSize>().unwrap_err().to_string();
        for want in ["tiny", "base", "small", "medium", "large-v3", "large-v3-turbo", ".bin"] {
            assert!(err.contains(want), "error should mention {want}: {err}");
        }
    }

    #[test]
    fn test_download_url_for_named_models() {
        let m: ModelSize = "large-v3-turbo".parse().unwrap();
        assert_eq!(
            m.download_url().as_deref(),
            Some("https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo.bin")
        );
        assert_eq!(ModelSize::File("x.bin".into()).download_url(), None);
    }

    #[test]
    fn test_ensure_model_uses_existing_file_path() {
        let path = std::env::temp_dir().join("brana-test-ggml-custom.bin");
        std::fs::write(&path, b"x").unwrap();
        let got = ensure_model(&ModelSize::File(path.clone())).unwrap();
        assert_eq!(got, path);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn test_ensure_model_missing_file_path_errors_without_download() {
        let path = std::env::temp_dir().join("brana-test-does-not-exist.bin");
        let _ = std::fs::remove_file(&path);
        let err = ensure_model(&ModelSize::File(path.clone())).unwrap_err().to_string();
        assert!(err.contains("not found"), "{err}");
        assert!(!path.exists(), "must not create or download the file");
    }
}
