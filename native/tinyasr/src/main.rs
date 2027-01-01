//! paseo-tinyasr: runs speech to text with tinyasr (and optional tinylid for automatic language
//! selection on multi-language models).
//!   paseo-tinyasr <model.tzf> <silero_vad.onnx> [tinylid.bin]
//! Each reply is "ok <bytes>\n" or "err <bytes>\n" followed by that many UTF-8 bytes.
//! The first reply confirms model load and carries the model's comma-separated language codes.
//! Requests on stdin:
//!   ctx <bytes>\n<utf8 context text>
//!   run <samples> <language or -> <CPU threads>\n<little-endian f32 PCM at 16 kHz>
//! Each `run` reply body is "<language>\t<text>".

use std::env;
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process;

fn reply(out: &mut impl Write, ok: bool, body: &str) -> io::Result<()> {
    writeln!(out, "{} {}", if ok { "ok" } else { "err" }, body.len())?;
    out.write_all(body.as_bytes())?;
    out.flush()
}

fn tag_eq(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes().zip(b.bytes()).all(|(x, y)| {
            x.eq_ignore_ascii_case(&y) || (matches!(x, b'-' | b'_') && matches!(y, b'-' | b'_'))
        })
}

fn alias_candidates(requested: &str) -> &'static [&'static str] {
    let lower = requested.trim().to_ascii_lowercase();
    match lower.as_str() {
        "zh-tw" | "zh-hk" | "zh-mo" | "zh-hant" | "zh_tw" | "zh_hk" | "zh_mo" | "zh_hant" => {
            &["zh-Hant", "zh-Hans"]
        }
        "zh" | "zh-cn" | "zh-sg" | "zh-hans" | "zh_cn" | "zh_sg" | "zh_hans" => {
            &["zh-Hans", "zh-Hant"]
        }
        "nb" | "nb-no" | "no" | "no-nb" | "no-bokmal" | "no-bokmål" => &["no-Bokmål"],
        "nn" | "nn-no" | "no-nn" | "no-nynorsk" => &["no-Nynorsk"],
        "sr-latn" | "sr_latn" => &["sr_latn", "sr"],
        "sr-cyrl" | "sr_cyrl" => &["sr"],
        "kmr" | "ku-latn" | "ku-kurmanji" => &["ku-Kurmanji"],
        "ckb" | "ku-arab" | "ku-sorani" => &["ku-Sorani"],
        _ => &[],
    }
}

/// Resolves an explicit user language tag against `codes`, returning `None` if this model has no
/// matching language.
fn match_language<'a>(codes: &'a [&'a str], requested: &str) -> Option<&'a str> {
    let trimmed = requested.trim();
    if trimmed.is_empty() || trimmed == "-" || trimmed.eq_ignore_ascii_case("auto") {
        return None;
    }
    if let Some(&exact) = codes.iter().find(|&&c| tag_eq(c, trimmed)) {
        return Some(exact);
    }
    for &alias in alias_candidates(trimmed) {
        if let Some(&hit) = codes.iter().find(|&&c| tag_eq(c, alias)) {
            return Some(hit);
        }
    }
    let base = trimmed.split(['-', '_']).next().unwrap_or("");
    if !base.is_empty()
        && let Some(&hit) = codes
            .iter()
            .find(|&&c| c.split(['-', '_']).next().is_some_and(|cb| tag_eq(cb, base)))
    {
        return Some(hit);
    }
    None
}

fn join_words(words: &[tinyasr::Word]) -> String {
    let mut text = String::new();
    for word in words {
        if !text.is_empty() && !word.join {
            text.push(' ');
        }
        text.push_str(&word.text);
    }
    text.trim().to_owned()
}

fn select_language(
    codes: &[&str],
    requested: &str,
    lid: Option<&tinyasr::lid::Model>,
    pcm: &[f32],
) -> String {
    if let Some(matched) = match_language(codes, requested) {
        return matched.to_owned();
    }
    if codes.len() == 1 {
        return codes[0].to_owned();
    }
    if let Some(lid) = lid
        && let Some((detected, _prob)) = lid.detect(pcm, codes)
    {
        return detected;
    }
    codes.first().copied().unwrap_or("en").to_owned()
}

fn load_lid(lid_path: &str, vad_path: &str) -> Result<tinyasr::lid::Model, String> {
    let lid_bytes = fs::read(lid_path).map_err(|e| format!("read {lid_path}: {e}"))?;
    let mut lid = tinyasr::lid::Model::from_bytes(&lid_bytes)
        .map_err(|e| format!("invalid tinylid model {lid_path}: {e}"))?;
    let vad_bytes = fs::read(vad_path).map_err(|e| format!("read {vad_path}: {e}"))?;
    lid.set_vad(&vad_bytes)
        .map_err(|e| format!("tinylid set_vad: {e}"))?;
    Ok(lid)
}

fn run_main() -> i32 {
    let stdout = io::stdout();
    let mut out = stdout.lock();
    let args: Vec<String> = env::args().collect();
    if args.len() != 3 && args.len() != 4 {
        let _ = reply(
            &mut out,
            false,
            "usage: paseo-tinyasr <model.tzf> <silero_vad.onnx> [tinylid.bin]",
        );
        return 1;
    }

    let asr_path = &args[1];
    let vad_path = &args[2];
    let lid_arg = args.get(3).map(String::as_str).filter(|p| !p.is_empty() && *p != "-");

    let mut models = match tinyasr::Models::load_file(asr_path, vad_path) {
        Ok(m) => m,
        Err(err) => {
            let _ = reply(&mut out, false, &format!("load model: {err}"));
            return 1;
        }
    };

    let mut lid = match lid_arg {
        Some(path) if Path::new(path).is_file() => match load_lid(path, vad_path) {
            Ok(m) => Some(m),
            Err(err) => {
                eprintln!("paseo-tinyasr: {err} (continuing without tinylid)");
                None
            }
        },
        _ => None,
    };

    let langs_csv = models.langs().join(",");
    if reply(&mut out, true, &langs_csv).is_err() {
        return 1;
    }

    let stdin = io::stdin();
    let mut reader = BufReader::new(stdin.lock());
    let mut line = String::new();
    let mut context = String::new();
    let mut current_threads: usize = 0;

    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {}
            Err(_) => break,
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            continue;
        }

        let mut parts = trimmed.split_whitespace();
        match parts.next() {
            Some("ctx") => {
                let Some(byte_len) = parts.next().and_then(|s| s.parse::<usize>().ok()) else {
                    if reply(&mut out, false, "invalid ctx header").is_err() {
                        break;
                    }
                    continue;
                };
                if byte_len > 1_048_576 {
                    let _ = reply(&mut out, false, "ctx payload too large");
                    break;
                }
                let mut buf = vec![0u8; byte_len];
                if reader.read_exact(&mut buf).is_err() {
                    break;
                }
                context = String::from_utf8_lossy(&buf).into_owned();
                if reply(&mut out, true, "").is_err() {
                    break;
                }
            }
            Some("run") => {
                let samples = parts.next().and_then(|s| s.parse::<usize>().ok());
                let language = parts.next();
                let threads = parts.next().and_then(|s| s.parse::<usize>().ok());
                let (Some(samples), Some(language), Some(threads)) = (samples, language, threads)
                else {
                    if reply(&mut out, false, "invalid run header").is_err() {
                        break;
                    }
                    continue;
                };
                let byte_len = match samples.checked_mul(4) {
                    Some(n) => n,
                    None => {
                        let _ = reply(&mut out, false, "sample count overflow");
                        break;
                    }
                };
                let mut raw = vec![0u8; byte_len];
                if reader.read_exact(&mut raw).is_err() {
                    break;
                }
                let pcm: Vec<f32> = raw
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|c| f32::from_le_bytes(*c))
                    .collect();

                let desired_threads = threads.max(1);
                if desired_threads != current_threads {
                    models.set_threads(desired_threads);
                    if let Some(lid_model) = lid.as_mut() {
                        lid_model.set_threads(desired_threads);
                    }
                    current_threads = desired_threads;
                }

                let codes = models.langs();
                let chosen_lang = select_language(&codes, language, lid.as_ref(), &pcm);
                match transcribe(&models, &chosen_lang, &pcm, &context) {
                    Ok(text) => {
                        let body = format!("{chosen_lang}\t{text}");
                        if reply(&mut out, true, &body).is_err() {
                            break;
                        }
                    }
                    Err(err) => {
                        if reply(&mut out, false, &err).is_err() {
                            break;
                        }
                    }
                }
            }
            _ => {
                if reply(&mut out, false, "unknown command").is_err() {
                    break;
                }
            }
        }
    }

    0
}

fn transcribe(
    models: &tinyasr::Models,
    lang: &str,
    pcm: &[f32],
    context: &str,
) -> Result<String, String> {
    let mut tx = tinyasr::Transcription::new(models, lang, tinyasr::DEFAULT_BEAM)?;
    let trimmed_ctx = context.trim();
    if !trimmed_ctx.is_empty() {
        tx.set_context(&[(trimmed_ctx, 1.5)], 0.0);
    }
    tx.push(pcm);
    tx.finish();
    let mut all_words = Vec::new();
    for piece in tx {
        all_words.extend(piece);
    }
    Ok(join_words(&all_words))
}

fn main() {
    process::exit(run_main());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_exact_alias_and_base_language_tags() {
        let zh = ["zh-Hans", "zh-Hant"];
        assert_eq!(match_language(&zh, "zh"), Some("zh-Hans"));
        assert_eq!(match_language(&zh, "zh-CN"), Some("zh-Hans"));
        assert_eq!(match_language(&zh, "zh-TW"), Some("zh-Hant"));
        assert_eq!(match_language(&zh, "zh-HK"), Some("zh-Hant"));
        assert_eq!(match_language(&zh, "en"), None);

        let romance = ["en", "es", "it", "pt"];
        assert_eq!(match_language(&romance, "pt-BR"), Some("pt"));
        assert_eq!(match_language(&romance, "ES"), Some("es"));
        assert_eq!(match_language(&romance, "auto"), None);
        assert_eq!(match_language(&romance, "-"), None);

        let nordic = ["nl", "sv", "no-Bokmål", "no-Nynorsk", "da", "is", "af"];
        assert_eq!(match_language(&nordic, "nb"), Some("no-Bokmål"));
        assert_eq!(match_language(&nordic, "nn"), Some("no-Nynorsk"));

        let south_slavic = ["bg", "sr", "sr_latn", "hr", "bs", "sl", "mk"];
        assert_eq!(match_language(&south_slavic, "sr-Latn"), Some("sr_latn"));

        let kurdish = ["ku-Kurmanji", "ku-Sorani"];
        assert_eq!(match_language(&kurdish, "ckb"), Some("ku-Sorani"));
        assert_eq!(match_language(&kurdish, "kmr"), Some("ku-Kurmanji"));
    }

    #[test]
    fn joins_words_respecting_join_flag() {
        let words = vec![
            tinyasr::Word { text: "Hello,".into(), start: 0.0, end: 0.3, join: false },
            tinyasr::Word { text: "world!".into(), start: 0.3, end: 0.6, join: false },
        ];
        assert_eq!(join_words(&words), "Hello, world!");

        let cjk = vec![
            tinyasr::Word { text: "你".into(), start: 0.0, end: 0.2, join: false },
            tinyasr::Word { text: "好".into(), start: 0.2, end: 0.4, join: true },
            tinyasr::Word { text: "！".into(), start: 0.4, end: 0.5, join: true },
        ];
        assert_eq!(join_words(&cjk), "你好！");
    }

    #[test]
    fn reply_frames_exact_byte_length() {
        let mut buf = Vec::new();
        reply(&mut buf, true, "en\tHello café").unwrap();
        let expected_len = "en\tHello café".len();
        assert_eq!(
            String::from_utf8(buf).unwrap(),
            format!("ok {expected_len}\nen\tHello café")
        );
    }
}
