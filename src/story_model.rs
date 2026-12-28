//! The Stories model: a small GGUF language model (Gemma 4 E2B, or Qwen3)
//! run with llama.cpp (llama-cpp-2 0.1.161). Lives on the model worker thread in models.rs; nothing
//! else calls it directly. Each family has its own chat format; the file's
//! own metadata says which family it is.
//!
//! Expects `model.gguf` in the model's folder (see `models::model_dir`).

use std::num::NonZeroU32;
use std::path::Path;
use std::sync::OnceLock;

use llama_cpp_2::context::params::LlamaContextParams;
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::params::LlamaModelParams;
use llama_cpp_2::model::LlamaModel;
use llama_cpp_2::sampling::LlamaSampler;

/// llama.cpp may be started only once per app run.
fn backend() -> Result<&'static LlamaBackend, String> {
    static BACKEND: OnceLock<Result<LlamaBackend, String>> = OnceLock::new();
    BACKEND
        .get_or_init(|| LlamaBackend::init().map_err(|e| format!("couldn't start llama.cpp: {e}")))
        .as_ref()
        .map_err(Clone::clone)
}

/// Which chat format a model file expects.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Family {
    /// Gemma 4: `<|turn>role … <turn|>`
    Gemma,
    /// Qwen and most others: ChatML `<|im_start|>role … <|im_end|>`
    ChatMl,
}

impl Family {
    fn from_architecture(arch: &str) -> Self {
        if arch.starts_with("gemma") { Family::Gemma } else { Family::ChatMl }
    }

    /// The whole prompt, ending where the model starts writing.
    fn prompt(self, system: &str, user: &str) -> String {
        match self {
            // thinking stays off: no <|think|> in the system turn
            Family::Gemma => format!(
                "<bos><|turn>system\n{system}<turn|>\n<|turn>user\n{user}<turn|>\n<|turn>model\n"
            ),
            // the empty think block keeps Qwen3 from reasoning out loud
            Family::ChatMl => format!(
                "<|im_start|>system\n{system}<|im_end|>\n<|im_start|>user\n{user}<|im_end|>\n<|im_start|>assistant\n<think>\n\n</think>\n\n"
            ),
        }
    }
}

/// Remove chat markers or a thinking block that slipped into the text.
fn clean(text: &str) -> String {
    let mut text = text.to_string();
    // a thinking block: keep what comes after it
    for end in ["<channel|>", "</think>"] {
        if let Some(at) = text.rfind(end) {
            text = text[at + end.len()..].to_string();
        }
    }
    // the end of the model's turn, if it was written out as text
    for stop in ["<turn|>", "<|turn>", "<|im_end|>", "<|im_start|>", "<end_of_turn>"] {
        if let Some(at) = text.find(stop) {
            text.truncate(at);
        }
    }
    text.trim().to_string()
}

pub struct StoryModel {
    model: LlamaModel,
    threads: usize,
    family: Family,
}

impl StoryModel {
    pub fn load(dir: &Path, threads: usize) -> Result<Self, String> {
        let path = dir.join("model.gguf");
        // the app makes the folder itself, so it owns it (see PhonemeModel::load)
        let _ = std::fs::create_dir_all(dir);
        if let Err(e) = std::fs::metadata(&path) {
            return Err(match e.kind() {
                std::io::ErrorKind::NotFound => format!("missing {}", path.display()),
                _ => format!("can't access {}: {e}", path.display()),
            });
        }
        let model = LlamaModel::load_from_file(backend()?, &path, &LlamaModelParams::default())
            .map_err(|e| format!("couldn't load model.gguf: {e}"))?;
        let family = Family::from_architecture(&model.meta_val_str("general.architecture").unwrap_or_default());
        Ok(Self { model, threads: threads.max(1), family })
    }

    /// Write a reply to `user` (following `system`), only ever choosing tokens
    /// that `grammar` (GBNF) allows; an empty grammar means write freely.
    pub fn generate(&self, system: &str, user: &str, grammar: &str, max_tokens: usize, seed: u32) -> Result<String, String> {
        let prompt = self.family.prompt(system, user);
        // leave at least one core for the screen, or the app freezes while writing
        let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2);
        let threads = self.threads.min(cores.saturating_sub(1)).max(1) as i32;
        let params = LlamaContextParams::default()
            .with_n_ctx(NonZeroU32::new(4096))
            .with_n_threads(threads)
            .with_n_threads_batch(threads);
        let mut ctx = self
            .model
            .new_context(backend()?, params)
            .map_err(|e| format!("couldn't make a context: {e}"))?;

        // the prompt carries its own chat markers (and Gemma's <bos>), so
        // special tokens are parsed but none are added
        let vocab = self.model.vocab();
        let tokens = vocab.tokenize(prompt.as_bytes(), false, true);
        if tokens.is_empty() {
            return Err("the prompt is empty".into());
        }
        let mut batch = LlamaBatch::new(tokens.len().max(512), 1);
        let last = tokens.len().saturating_sub(1);
        for (i, token) in tokens.iter().enumerate() {
            batch
                .add(*token, i as i32, &[0], i == last)
                .map_err(|e| format!("prompt too long: {e}"))?;
        }
        ctx.decode(&mut batch).map_err(|e| format!("couldn't read the prompt: {e}"))?;

        // an empty grammar means: write freely (the app checks the story afterwards)
        let mut samplers = Vec::new();
        if !grammar.trim().is_empty() {
            samplers.push(
                LlamaSampler::grammar(&self.model, grammar, "root").map_err(|e| format!("bad word list: {e}"))?,
            );
        }
        samplers.extend([
            LlamaSampler::top_k(40),
            LlamaSampler::top_p(0.9, 1),
            LlamaSampler::temp(0.7),
            LlamaSampler::dist(seed),
        ]);
        let mut sampler = LlamaSampler::chain_simple(samplers);

        let mut out: Vec<u8> = Vec::new();
        let mut position = tokens.len() as i32;
        for _ in 0..max_tokens {
            // sample() already tells every sampler (and the grammar) which token was
            // picked; accepting it a second time makes llama.cpp's grammar abort the app
            let token = sampler.sample(&ctx, batch.n_tokens() - 1);
            if vocab.is_eog(token) {
                break;
            }
            // an end-of-turn marker the file doesn't flag as "end": stop too
            let marker = vocab.token_to_piece(token, true, None);
            if [&b"<turn|>"[..], b"<|im_end|>", b"<end_of_turn>"].contains(&marker.as_slice()) {
                break;
            }
            out.extend(vocab.token_to_piece(token, false, None));
            batch.clear();
            batch.add(token, position, &[0], true).map_err(|e| format!("story too long: {e}"))?;
            position += 1;
            ctx.decode(&mut batch).map_err(|e| format!("writing failed: {e}"))?;
        }
        Ok(clean(&String::from_utf8_lossy(&out)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_family_gets_its_own_chat_format() {
        assert_eq!(Family::from_architecture("gemma4"), Family::Gemma);
        assert_eq!(Family::from_architecture("qwen3"), Family::ChatMl);
        let g = Family::Gemma.prompt("Be brief.", "Ciao?");
        assert_eq!(g, "<bos><|turn>system\nBe brief.<turn|>\n<|turn>user\nCiao?<turn|>\n<|turn>model\n");
        assert!(Family::ChatMl.prompt("a", "b").ends_with("<|im_start|>assistant\n<think>\n\n</think>\n\n"));
    }

    #[test]
    fn stray_markers_are_removed() {
        assert_eq!(clean("Il cane dorme.<turn|>\n<|turn>user"), "Il cane dorme.");
        assert_eq!(clean("<|channel>thought\nhmm<channel|>Marco è a casa."), "Marco è a casa.");
        assert_eq!(clean("  Va in cucina.  "), "Va in cucina.");
    }
}
