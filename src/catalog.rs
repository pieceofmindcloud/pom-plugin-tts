//! The voice packages this build offers, pinned by URL, size and SHA-256
//! (sherpa-onnx's `tts-models` release). A package unpacks to a folder of
//! its own name; its voices are `<engine>:<name>`.

use serde_json::{json, Value};

const RELEASE: &str = "https://github.com/k2-fsa/sherpa-onnx/releases/download/tts-models";

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Engine {
    Kokoro,
    Piper,
}

impl Engine {
    pub fn code(self) -> &'static str {
        match self {
            Engine::Kokoro => "kokoro",
            Engine::Piper => "piper",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Package {
    pub name: &'static str,
    pub engine: Engine,
    pub size: u64,
    pub sha256: &'static str,
    /// Display name for the screen.
    pub label: &'static str,
    /// The voice's license, as its model card gives it (shown on the screen
    /// and in NOTICE).
    pub license: &'static str,
    pub license_url: &'static str,
    /// Whether that license allows commercial use; the screen warns otherwise.
    pub commercial: bool,
}

const CC0_DATASETS: &str = "https://github.com/OHF-Voice/voice-datasets";

impl Package {
    pub fn url(&self) -> String {
        format!("{RELEASE}/{}.tar.bz2", self.name)
    }
}

pub const PACKAGES: &[Package] = &[
    Package {
        name: "kokoro-multi-lang-v1_0",
        engine: Engine::Kokoro,
        size: 349_886_476,
        sha256: "60703707bc05ccd48d60e1eb723f38b07d6e474795a0b6a588d7220400e0f7a4",
        label: "Kokoro v1.0 (multilingual)",
        license: "Apache-2.0",
        license_url: "https://huggingface.co/hexgrad/Kokoro-82M",
        commercial: true,
    },
    Package {
        name: "vits-piper-pt_BR-faber-medium",
        engine: Engine::Piper,
        size: 67_183_065,
        sha256: "7add3f923ad6bc25ca8a192805fd1a64d1b3893e4611c4a9719545a825039a83",
        label: "Piper pt-BR Faber",
        license: "CC0-1.0",
        license_url: CC0_DATASETS,
        commercial: true,
    },
    Package {
        name: "vits-piper-pt_BR-cadu-medium",
        engine: Engine::Piper,
        size: 67_207_562,
        sha256: "aba78157d4b89acc17ddef15a70f4b2474f4c189d4de6035002ac7fec9d5d303",
        label: "Piper pt-BR Cadu",
        license: "CC0-1.0",
        license_url: CC0_DATASETS,
        commercial: true,
    },
    Package {
        name: "vits-piper-pt_BR-jeff-medium",
        engine: Engine::Piper,
        size: 67_207_052,
        sha256: "da4c870fc7b20600c74261b3e1dd1c816da2ce063e18c46e1f2cd86dea88f3f0",
        label: "Piper pt-BR Jeff",
        license: "CC0-1.0",
        license_url: CC0_DATASETS,
        commercial: true,
    },
    Package {
        name: "vits-piper-en_US-lessac-medium",
        engine: Engine::Piper,
        size: 67_230_653,
        sha256: "9e3febfacf0abf4270172d2958bcec246032b7e88efc2720840cc80c93de334e",
        label: "Piper en-US Lessac",
        license: "Blizzard 2013 research licence",
        license_url: "https://www.cstr.ed.ac.uk/projects/blizzard/2013/lessac_blizzard2013/license.html",
        commercial: false,
    },
    Package {
        name: "vits-piper-en_US-amy-medium",
        engine: Engine::Piper,
        size: 67_223_746,
        sha256: "9a5d1fc497f85e8022b785bff5f8105203b1e33099ee6265203efc70b0cb0264",
        label: "Piper en-US Amy",
        license: "Mycroft mimic3 dataset (terms not stated)",
        license_url: "https://github.com/MycroftAI/mimic3-voices",
        commercial: false,
    },
    Package {
        name: "vits-piper-es_ES-davefx-medium",
        engine: Engine::Piper,
        size: 67_184_952,
        sha256: "a3f6beb54a9cb893279f72978a22f807a4d9fc9c7848157b524d5cc7b7f58b22",
        label: "Piper es-ES Davefx",
        license: "CC0-1.0",
        license_url: CC0_DATASETS,
        commercial: true,
    },
];

pub fn package(name: &str) -> Option<&'static Package> {
    PACKAGES.iter().find(|p| p.name == name)
}

/// One voice: what the node lists, and what the engine needs to speak it.
#[derive(Debug, Clone, PartialEq)]
pub struct Voice {
    pub id: String,
    pub engine: Engine,
    pub name: String,
    /// BCP 47 (`pt-BR`).
    pub lang: String,
    pub gender: &'static str,
    pub sid: i32,
    /// The espeak-ng language Kokoro reads with (`pt-br`); none for Piper.
    pub espeak: Option<&'static str>,
}

impl Voice {
    pub fn listing(&self) -> Value {
        json!({"id": self.id, "engine": self.engine.code(), "name": self.name,
               "lang": self.lang, "gender": self.gender})
    }
}

/// Kokoro v1.0's speakers in `voices.bin` order (the model's `speaker_names`).
const KOKORO_SPEAKERS: &[&str] = &[
    "af_alloy",
    "af_aoede",
    "af_bella",
    "af_heart",
    "af_jessica",
    "af_kore",
    "af_nicole",
    "af_nova",
    "af_river",
    "af_sarah",
    "af_sky",
    "am_adam",
    "am_echo",
    "am_eric",
    "am_fenrir",
    "am_liam",
    "am_michael",
    "am_onyx",
    "am_puck",
    "am_santa",
    "bf_alice",
    "bf_emma",
    "bf_isabella",
    "bf_lily",
    "bm_daniel",
    "bm_fable",
    "bm_george",
    "bm_lewis",
    "ef_dora",
    "em_alex",
    "ff_siwis",
    "hf_alpha",
    "hf_beta",
    "hm_omega",
    "hm_psi",
    "if_sara",
    "im_nicola",
    "jf_alpha",
    "jf_gongitsune",
    "jf_nezumi",
    "jf_tebukuro",
    "jm_kumo",
    "pf_dora",
    "pm_alex",
    "pm_santa",
    "zf_xiaobei",
    "zf_xiaoni",
    "zf_xiaoxiao",
    "zf_xiaoyi",
    "zm_yunjian",
    "zm_yunxi",
    "zm_yunxia",
    "zm_yunyang",
    "em_santa",
];

/// The language of a Kokoro speaker's prefix: BCP 47 and espeak-ng. Hindi
/// and Japanese need dictionaries this package does not carry; they are
/// left out. Chinese reads with the package's own lexicon (no espeak).
fn kokoro_language(prefix: char) -> Option<(&'static str, Option<&'static str>)> {
    Some(match prefix {
        'a' => ("en-US", Some("en-us")),
        'b' => ("en-GB", Some("en-gb")),
        'e' => ("es-ES", Some("es")),
        'f' => ("fr-FR", Some("fr-fr")),
        'i' => ("it-IT", Some("it")),
        'p' => ("pt-BR", Some("pt-br")),
        'z' => ("zh-CN", None),
        _ => return None,
    })
}

fn title(word: &str) -> String {
    let mut chars = word.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// The voices a package offers.
pub fn voices(package: &Package) -> Vec<Voice> {
    match package.engine {
        Engine::Kokoro => KOKORO_SPEAKERS
            .iter()
            .enumerate()
            .filter_map(|(sid, speaker)| {
                let mut chars = speaker.chars();
                let (lang, espeak) = kokoro_language(chars.next()?)?;
                let gender = if chars.next()? == 'f' {
                    "female"
                } else {
                    "male"
                };
                Some(Voice {
                    id: format!("kokoro:{speaker}"),
                    engine: Engine::Kokoro,
                    name: title(speaker.split('_').nth(1)?),
                    lang: lang.into(),
                    gender,
                    sid: sid as i32,
                    espeak,
                })
            })
            .collect(),
        Engine::Piper => {
            // `vits-piper-<lang>-<name>-<quality>`.
            let rest = package.name.trim_start_matches("vits-piper-");
            let mut parts = rest.splitn(2, '-');
            let lang = parts.next().unwrap_or_default().replace('_', "-");
            let name = parts
                .next()
                .unwrap_or_default()
                .split('-')
                .next()
                .unwrap_or_default();
            let gender = if ["lessac", "amy"].contains(&name) {
                "female"
            } else {
                "male"
            };
            vec![Voice {
                id: format!("piper:{rest}"),
                engine: Engine::Piper,
                name: title(name),
                lang,
                gender,
                sid: 0,
                espeak: None,
            }]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_package_names_its_license_and_the_restricted_ones_say_so() {
        for package in PACKAGES {
            assert!(!package.license.is_empty(), "{}", package.name);
            assert!(package.license_url.starts_with("https://"), "{}", package.name);
        }
        let restricted: Vec<_> = PACKAGES
            .iter()
            .filter(|p| !p.commercial)
            .map(|p| p.name)
            .collect();
        assert_eq!(
            restricted,
            ["vits-piper-en_US-lessac-medium", "vits-piper-en_US-amy-medium"]
        );
    }

    #[test]
    fn kokoro_speaker_ids_follow_the_model_order() {
        let list = voices(package("kokoro-multi-lang-v1_0").unwrap());
        let dora = list.iter().find(|v| v.id == "kokoro:pf_dora").unwrap();
        assert_eq!(
            (dora.sid, dora.lang.as_str(), dora.espeak),
            (42, "pt-BR", Some("pt-br"))
        );
        assert_eq!(dora.name, "Dora");
        let alex = list.iter().find(|v| v.id == "kokoro:pm_alex").unwrap();
        assert_eq!((alex.sid, alex.gender), (43, "male"));
        assert_eq!(
            list.iter().find(|v| v.id == "kokoro:em_santa").unwrap().sid,
            53
        );
        assert!(list
            .iter()
            .all(|v| !v.id.starts_with("kokoro:j") && !v.id.starts_with("kokoro:h")));
    }

    #[test]
    fn a_piper_package_is_one_voice_named_after_it() {
        let list = voices(package("vits-piper-pt_BR-faber-medium").unwrap());
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, "piper:pt_BR-faber-medium");
        assert_eq!(
            (list[0].lang.as_str(), list[0].name.as_str()),
            ("pt-BR", "Faber")
        );
    }

    #[test]
    fn every_package_is_pinned() {
        for p in PACKAGES {
            assert_eq!(p.sha256.len(), 64, "{}", p.name);
            assert!(p.size > 0 && p.url().ends_with(".tar.bz2"));
            assert!(!voices(p).is_empty());
        }
    }
}
