use crate::embedder::{Embedder, center};
use crate::error::{ArchiveError, Result};
use crate::paths::{Paths, create_private_dir};
use crate::settings::Settings;
use crate::text::sha256_hex;
use ort::environment::Environment;
use ort::session::Session;
use ort::session::builder::AutoDevicePolicy;
use ort::value::Tensor;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use tokenizers::Tokenizer;

const MODEL: &str = "multilingual-e5-small-int8";
const SOURCE: &str = "https://huggingface.co/Xenova/multilingual-e5-small/resolve/761b726dd34fb83930e26aab4e9ac3899aa1fa78";
const FILES: [(&str, &str, &str); 2] = [
    (
        "onnx/model_int8.onnx",
        "model.onnx",
        "4d24e2bc01a447951524466ef533e52944bf48509e6552810bcee1a2711cb02c",
    ),
    (
        "tokenizer.json",
        "tokenizer.json",
        "0b44a9d7b51c3c62626640cda0e2c2f70fdacdc25bbbd68038369d14ebdf4c39",
    ),
];

const BEGIN: i64 = 0;
const PAD: i64 = 1;
const END: i64 = 2;
/// What the model reads at once, without the tokens that begin and end it.
const WINDOW: usize = 510;
const BATCH: usize = 12;
const THREADS: usize = 4;

type Failure = Box<dyn std::error::Error + Send + Sync>;

/// The multilingual E5 model, run on this computer.
pub struct LocalModel {
    dir: PathBuf,
    loaded: Option<(Session, Tokenizer)>,
}

impl LocalModel {
    pub fn installed(paths: &Paths) -> Option<Self> {
        let dir = paths.models_dir().join(MODEL);
        dir.is_dir().then_some(Self { dir, loaded: None })
    }

    fn load(&self) -> Result<(Session, Tokenizer), Failure> {
        let session = Session::builder(environment()?)?
            .with_auto_device(AutoDevicePolicy::PreferCPU)
            .map_err(|e| e.to_string())?
            .with_intra_threads(THREADS)
            .map_err(|e| e.to_string())?
            .commit_from_file(self.dir.join("model.onnx"))?;
        let tokenizer = Tokenizer::from_file(self.dir.join("tokenizer.json"))?;
        Ok((session, tokenizer))
    }

    fn embed(&mut self, prefix: &str, texts: &[&str]) -> Result<Vec<Vec<f32>>, Failure> {
        if self.loaded.is_none() {
            self.loaded = Some(self.load()?);
        }
        let (session, tokenizer) = self.loaded.as_mut().ok_or("not loaded")?;
        let mut windows: Vec<(usize, Vec<i64>)> = Vec::new();
        for (i, text) in texts.iter().enumerate() {
            let encoded = tokenizer.encode(format!("{prefix}{text}"), false)?;
            for window in encoded.get_ids().chunks(WINDOW) {
                let mut tokens = vec![BEGIN];
                tokens.extend(window.iter().map(|id| i64::from(*id)));
                tokens.push(END);
                windows.push((i, tokens));
            }
        }
        // Texts of a similar length together, so that little is padding.
        windows.sort_by_key(|(_, tokens)| tokens.len());
        let mut parts: Vec<Vec<Vec<f32>>> = vec![Vec::new(); texts.len()];
        for batch in windows.chunks(BATCH) {
            for ((i, _), vector) in batch.iter().zip(infer(session, batch)?) {
                parts[*i].push(vector);
            }
        }
        Ok(parts
            .iter()
            .map(|windows| center(windows).ok_or("no direction"))
            .collect::<Result<_, _>>()?)
    }
}

/// ONNX Runtime allows one environment in a process.
fn environment() -> Result<&'static Environment, Failure> {
    static ENVIRONMENT: OnceLock<Result<Environment, String>> = OnceLock::new();
    ENVIRONMENT
        .get_or_init(|| {
            ort::init()
                .with_telemetry(false)
                .build()
                .map_err(|e| e.to_string())
        })
        .as_ref()
        .map_err(|e| e.clone().into())
}

fn infer(session: &mut Session, batch: &[(usize, Vec<i64>)]) -> Result<Vec<Vec<f32>>, Failure> {
    let length = batch.iter().map(|(_, t)| t.len()).max().unwrap_or(0);
    let shape = [batch.len(), length];
    let mut tokens = vec![PAD; batch.len() * length];
    let mut mask = vec![0i64; tokens.len()];
    for (row, (_, ids)) in batch.iter().enumerate() {
        let at = row * length..row * length + ids.len();
        tokens[at.clone()].copy_from_slice(ids);
        mask[at].fill(1);
    }
    let mut inputs = ort::inputs![
        "input_ids" => Tensor::from_array((shape, tokens))?,
        "attention_mask" => Tensor::from_array((shape, mask))?
    ];
    if session
        .inputs()
        .iter()
        .any(|i| i.name() == "token_type_ids")
    {
        let types = Tensor::from_array((shape, vec![0i64; batch.len() * length]))?;
        inputs.push(("token_type_ids".into(), types.into()));
    }
    let outputs = session.run(inputs)?;
    let (_, data) = outputs[0].try_extract_tensor::<f32>()?;
    let width = data.len() / (batch.len() * length);
    if width == 0 || data.len() != batch.len() * length * width {
        return Err("unexpected output".into());
    }
    batch
        .iter()
        .zip(data.chunks_exact(length * width))
        .map(|((_, ids), rows)| {
            let tokens: Vec<Vec<f32>> = rows
                .chunks_exact(width)
                .take(ids.len())
                .map(<[f32]>::to_vec)
                .collect();
            center(&tokens).ok_or_else(|| "no direction".into())
        })
        .collect()
}

impl Embedder for LocalModel {
    fn model(&self) -> &str {
        MODEL
    }

    fn threshold(&self) -> f32 {
        0.15
    }

    fn passages(&mut self, texts: &[&str]) -> Result<Vec<Vec<f32>>> {
        self.embed("passage: ", texts)
            .map_err(|_| ArchiveError::SemanticUnavailable)
    }

    fn query(&mut self, text: &str) -> Result<Vec<f32>> {
        self.embed("query: ", &[text])
            .ok()
            .and_then(|mut vectors| vectors.pop())
            .ok_or(ArchiveError::SemanticUnavailable)
    }
}

/// Downloads the model, or checks the one that is there.
pub fn install_model(paths: &Paths) -> Result<&'static str> {
    Settings::read(paths)?;
    let models = paths.models_dir();
    let installed = models.join(MODEL);
    create_private_dir(&models).map_err(ArchiveError::Install)?;
    if installed.is_dir() {
        verify(&installed)?;
        return Ok(MODEL);
    }
    let stage = tempfile::tempdir_in(&models).map_err(ArchiveError::Install)?;
    for (remote, name, _) in FILES {
        let mut file =
            std::fs::File::create(stage.path().join(name)).map_err(ArchiveError::Install)?;
        download(&format!("{SOURCE}/{remote}"), &mut file)
            .map_err(|e| ArchiveError::Install(std::io::Error::other(e.to_string())))?;
    }
    verify(stage.path())?;
    std::fs::rename(stage.path(), &installed).map_err(ArchiveError::Install)?;
    Ok(MODEL)
}

fn download(url: &str, file: &mut std::fs::File) -> Result<(), Failure> {
    let mut response = ureq::get(url).config().https_only(true).build().call()?;
    std::io::copy(&mut response.body_mut().as_reader(), file)?;
    Ok(())
}

fn verify(dir: &Path) -> Result<()> {
    for (_, name, expected) in FILES {
        let bytes = std::fs::read(dir.join(name)).map_err(ArchiveError::Install)?;
        if sha256_hex(&bytes) != expected {
            return Err(ArchiveError::Install(std::io::Error::other(format!(
                "{name} is not the expected file"
            ))));
        }
    }
    Ok(())
}
