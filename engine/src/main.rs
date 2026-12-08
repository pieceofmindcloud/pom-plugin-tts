//! `pom-tts-engine`: the TTS plugin's speech server, one child process of the
//! plugin host. It speaks with the voice packages the plugin downloaded
//! (Kokoro and Piper, through sherpa-onnx) and answers WAV on loopback.
//!
//! `pom-tts-engine --port <port> --catalog <voices.json>`, with the bearer
//! token in `POM_TTS_TOKEN`:
//!
//! - `GET /pom/health` -> `{"status": "ok", "loaded": [..]}`;
//! - `POST /pom/speak` `{voice, text, speed}` -> `audio/wav` (16-bit PCM mono).
//!
//! The catalog maps a voice id to its package (`{"voices": {"kokoro:pf_dora":
//! {"engine": "kokoro", "dir": "..", "sid": 42, "lang": "pt-br"}}}`); it is
//! read again when the plugin rewrites it. A package's model loads on its
//! first utterance and the two most recent stay loaded.

use serde_json::{json, Value};
use sherpa_onnx::{
    GenerationConfig, OfflineTts, OfflineTtsConfig, OfflineTtsKokoroModelConfig,
    OfflineTtsModelConfig, OfflineTtsVitsModelConfig,
};
use std::io::Read;
use std::path::PathBuf;
use std::time::SystemTime;

const LOADED: usize = 2;
const MAX_BODY: u64 = 64 * 1024;
const MAX_CHARS: usize = 4096;

#[derive(Debug, Clone, PartialEq)]
struct Voice {
    engine: String,
    dir: PathBuf,
    sid: i32,
    lang: Option<String>,
}

fn voice_of(entry: &Value) -> Option<Voice> {
    Some(Voice {
        engine: entry["engine"].as_str()?.to_owned(),
        dir: PathBuf::from(entry["dir"].as_str()?),
        sid: entry["sid"].as_i64().unwrap_or(0) as i32,
        lang: entry["lang"]
            .as_str()
            .filter(|l| !l.is_empty())
            .map(str::to_owned),
    })
}

struct Catalog {
    path: PathBuf,
    modified: Option<SystemTime>,
    voices: Value,
}

impl Catalog {
    fn voice(&mut self, id: &str) -> Option<Voice> {
        let modified = std::fs::metadata(&self.path)
            .and_then(|m| m.modified())
            .ok();
        if modified != self.modified {
            self.modified = modified;
            self.voices = std::fs::read_to_string(&self.path)
                .ok()
                .and_then(|text| serde_json::from_str::<Value>(&text).ok())
                .map(|v| v["voices"].clone())
                .unwrap_or(Value::Null);
        }
        voice_of(&self.voices[id])
    }
}

/// The model files of a package, by engine.
fn model_config(voice: &Voice) -> Result<OfflineTtsModelConfig, String> {
    let dir = &voice.dir;
    let path = |name: &str| Some(dir.join(name).display().to_string());
    let threads = std::thread::available_parallelism()
        .map(|n| n.get().clamp(1, 4) as i32)
        .unwrap_or(2);
    let mut model = OfflineTtsModelConfig {
        num_threads: threads,
        provider: Some("cpu".into()),
        ..Default::default()
    };
    match voice.engine.as_str() {
        "kokoro" => {
            let lexicons: Vec<String> = ["lexicon-us-en.txt", "lexicon-zh.txt"]
                .iter()
                .map(|name| dir.join(name))
                .filter(|p| p.is_file())
                .map(|p| p.display().to_string())
                .collect();
            model.kokoro = OfflineTtsKokoroModelConfig {
                model: path("model.onnx"),
                voices: path("voices.bin"),
                tokens: path("tokens.txt"),
                data_dir: path("espeak-ng-data"),
                lexicon: (!lexicons.is_empty()).then(|| lexicons.join(",")),
                lang: voice.lang.clone(),
                ..Default::default()
            };
        }
        "piper" => {
            let onnx = std::fs::read_dir(dir)
                .map_err(|e| format!("{}: {e}", dir.display()))?
                .flatten()
                .map(|e| e.path())
                .find(|p| p.extension().is_some_and(|x| x == "onnx"))
                .ok_or("the Piper package has no .onnx model")?;
            model.vits = OfflineTtsVitsModelConfig {
                model: Some(onnx.display().to_string()),
                tokens: path("tokens.txt"),
                data_dir: path("espeak-ng-data"),
                ..Default::default()
            };
        }
        other => return Err(format!("unknown engine {other}")),
    }
    Ok(model)
}

/// The loaded models, most recent first.
struct Models(Vec<(PathBuf, String, OfflineTts)>);

impl Models {
    fn get(&mut self, voice: &Voice) -> Result<&OfflineTts, String> {
        let key = (voice.dir.clone(), voice.lang.clone().unwrap_or_default());
        if let Some(at) = self
            .0
            .iter()
            .position(|(dir, lang, _)| *dir == key.0 && *lang == key.1)
        {
            let entry = self.0.remove(at);
            self.0.insert(0, entry);
        } else {
            let config = OfflineTtsConfig {
                model: model_config(voice)?,
                max_num_sentences: 1,
                ..Default::default()
            };
            let started = std::time::Instant::now();
            let tts = OfflineTts::create(&config)
                .ok_or_else(|| format!("could not load {}", voice.dir.display()))?;
            eprintln!("loaded {} in {:?}", voice.dir.display(), started.elapsed());
            self.0.insert(0, (key.0, key.1, tts));
            self.0.truncate(LOADED);
        }
        Ok(&self.0[0].2)
    }

    fn names(&self) -> Vec<String> {
        self.0
            .iter()
            .filter_map(|(dir, _, _)| dir.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .collect()
    }
}

/// 16-bit PCM mono WAV.
fn wav(samples: &[f32], rate: u32) -> Vec<u8> {
    let data = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data.to_le_bytes());
    for sample in samples {
        let value = (sample.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
        out.extend_from_slice(&value.to_le_bytes());
    }
    out
}

fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|at| args.get(at + 1))
        .cloned()
}

type Reply = tiny_http::Response<std::io::Cursor<Vec<u8>>>;

fn json_reply(status: u16, body: Value) -> Reply {
    tiny_http::Response::from_data(body.to_string().into_bytes())
        .with_status_code(status)
        .with_header(
            "Content-Type: application/json"
                .parse::<tiny_http::Header>()
                .unwrap(),
        )
}

fn speak(
    request: &mut tiny_http::Request,
    catalog: &mut Catalog,
    models: &mut Models,
) -> Result<Vec<u8>, (u16, String)> {
    let mut body = Vec::new();
    request
        .as_reader()
        .take(MAX_BODY + 1)
        .read_to_end(&mut body)
        .map_err(|e| (400, e.to_string()))?;
    if body.len() as u64 > MAX_BODY {
        return Err((413, "the request is too large".into()));
    }
    let body: Value = serde_json::from_slice(&body).map_err(|e| (400, e.to_string()))?;
    let text = body["text"].as_str().unwrap_or_default().trim();
    if text.is_empty() {
        return Err((400, "there is no text to speak".into()));
    }
    if text.chars().count() > MAX_CHARS {
        return Err((
            400,
            format!("the text is longer than {MAX_CHARS} characters"),
        ));
    }
    let id = body["voice"].as_str().unwrap_or_default();
    let voice = catalog
        .voice(id)
        .ok_or_else(|| (404, format!("this machine has no voice {id:?}")))?;
    let speed = body["speed"].as_f64().unwrap_or(1.0).clamp(0.25, 4.0) as f32;
    let tts = models.get(&voice).map_err(|e| (500, e))?;
    let audio = tts
        .generate_with_config(
            text,
            &GenerationConfig {
                sid: voice.sid,
                speed,
                ..Default::default()
            },
            None::<fn(&[f32], f32) -> bool>,
        )
        .ok_or((500, "the synthesis failed".to_owned()))?;
    Ok(wav(audio.samples(), audio.sample_rate() as u32))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let port: u16 = arg(&args, "--port")
        .and_then(|p| p.parse().ok())
        .unwrap_or_else(|| {
            eprintln!("usage: pom-tts-engine --port <port> --catalog <voices.json>");
            std::process::exit(2)
        });
    let catalog_path = arg(&args, "--catalog")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            eprintln!("--catalog is required");
            std::process::exit(2)
        });
    let token = std::env::var("POM_TTS_TOKEN").unwrap_or_default();
    if token.is_empty() {
        eprintln!("POM_TTS_TOKEN is required");
        std::process::exit(2);
    }
    let server = tiny_http::Server::http(("127.0.0.1", port)).unwrap_or_else(|e| {
        eprintln!("cannot listen on 127.0.0.1:{port}: {e}");
        std::process::exit(1)
    });
    eprintln!("listening on 127.0.0.1:{port}");
    let mut catalog = Catalog {
        path: catalog_path,
        modified: None,
        voices: Value::Null,
    };
    let mut models = Models(Vec::new());
    let bearer = format!("Bearer {token}");
    for mut request in server.incoming_requests() {
        let authorized = request
            .headers()
            .iter()
            .any(|h| h.field.equiv("Authorization") && h.value.as_str() == bearer);
        let path = request
            .url()
            .split('?')
            .next()
            .unwrap_or_default()
            .to_owned();
        let reply = match (request.method(), path.as_str()) {
            (tiny_http::Method::Get, "/pom/health") => {
                json_reply(200, json!({"status": "ok", "loaded": models.names()}))
            }
            _ if !authorized => json_reply(401, json!({"error": "unauthorized"})),
            (tiny_http::Method::Post, "/pom/speak") => {
                let started = std::time::Instant::now();
                match speak(&mut request, &mut catalog, &mut models) {
                    Ok(bytes) => {
                        eprintln!("spoke {} bytes in {:?}", bytes.len(), started.elapsed());
                        tiny_http::Response::from_data(bytes).with_header(
                            "Content-Type: audio/wav"
                                .parse::<tiny_http::Header>()
                                .unwrap(),
                        )
                    }
                    Err((status, error)) => json_reply(status, json!({"error": error})),
                }
            }
            _ => json_reply(404, json!({"error": "not found"})),
        };
        let _ = request.respond(reply);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wav_header_matches_its_samples() {
        let bytes = wav(&[0.0, 1.0, -1.0], 24_000);
        assert_eq!(&bytes[0..4], b"RIFF");
        assert_eq!(
            u32::from_le_bytes(bytes[24..28].try_into().unwrap()),
            24_000
        );
        assert_eq!(u32::from_le_bytes(bytes[40..44].try_into().unwrap()), 6);
        assert_eq!(
            i16::from_le_bytes(bytes[46..48].try_into().unwrap()),
            i16::MAX
        );
        assert_eq!(bytes.len(), 50);
    }

    #[test]
    fn the_catalog_is_read_again_when_rewritten() {
        let dir = std::env::temp_dir().join(format!("tts-engine-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("voices.json");
        std::fs::write(
            &path,
            r#"{"voices": {"a": {"engine": "piper", "dir": "/p"}}}"#,
        )
        .unwrap();
        let mut catalog = Catalog {
            path: path.clone(),
            modified: None,
            voices: Value::Null,
        };
        assert_eq!(catalog.voice("a").unwrap().engine, "piper");
        assert!(catalog.voice("b").is_none());
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(
            &path,
            r#"{"voices": {"b": {"engine": "kokoro", "dir": "/k", "sid": 42, "lang": "pt-br"}}}"#,
        )
        .unwrap();
        let b = catalog.voice("b").unwrap();
        assert_eq!((b.sid, b.lang.as_deref()), (42, Some("pt-br")));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_unknown_engine_is_refused() {
        let voice = Voice {
            engine: "x".into(),
            dir: std::path::Path::new("/").into(),
            sid: 0,
            lang: None,
        };
        assert!(model_config(&voice).is_err());
    }
}
