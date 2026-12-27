//! `docula ocr-models` and the OCR engine of `docula extract`.

use clap::{Args, Subcommand};
use docula::ocr::native::ModelFile;
use docula::ocr::{ModelStore, NativeOcrEngine, OcrEngine, OcrError};
use docula::{DoculaConfig, SpatialSpan};
use image::RgbaImage;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

#[derive(Args, Debug)]
pub struct ModelsArgs {
    #[command(subcommand)]
    command: ModelsCommand,

    /// Model directory (default: `[ocr] model_dir` of --config, then $DOCULA_OCR_MODELS, then docula/ocr in
    /// the user's cache directory)
    #[arg(long, global = true)]
    dir: Option<PathBuf>,

    /// Configuration file (TOML)
    #[arg(long, global = true, value_name = "FILE")]
    config: Option<PathBuf>,
}

#[derive(Subcommand, Debug)]
enum ModelsCommand {
    /// Downloads the OCR models and checks their SHA-256 (the only command that uses the network)
    Download,
    /// Checks that the models are installed and are the pinned files
    Verify,
}

/// The model directory named on the command line, else the one of the configuration, else the default.
pub fn store(dir: Option<PathBuf>, config: &DoculaConfig) -> Result<ModelStore, OcrError> {
    dir.map_or_else(
        || ModelStore::from_config(config),
        |dir| Ok(ModelStore::new(dir)),
    )
}

pub fn handle_models(args: ModelsArgs) -> Result<(), Box<dyn std::error::Error>> {
    let config = args.config.map(DoculaConfig::from_file).transpose()?;
    let store = store(args.dir, &config.unwrap_or_default())?;
    match args.command {
        ModelsCommand::Download => {
            println!("{}", ModelStore::ATTRIBUTION);
            for ModelFile { name, url, sha256 } in ModelStore::FILES {
                println!("- {name}\n    {url}\n    sha256 {sha256}");
            }
            let fetched = store.download()?;
            println!(
                "Downloaded {} file(s) to {}",
                fetched.len(),
                store.dir().display()
            );
        }
        ModelsCommand::Verify => {
            store.verify()?;
            println!(
                "The models in {} are the pinned files",
                store.dir().display()
            );
        }
    }
    Ok(())
}

/// Loads the models when the first scanned page needs them, so digital documents work without any.
pub struct LazyOcrEngine {
    store: ModelStore,
    engine: Mutex<Option<NativeOcrEngine>>,
}

impl LazyOcrEngine {
    pub fn new(store: ModelStore) -> Self {
        Self {
            store,
            engine: Mutex::new(None),
        }
    }
}

impl OcrEngine for LazyOcrEngine {
    fn extract_spans(&self, image: &RgbaImage) -> Result<Vec<SpatialSpan>, OcrError> {
        // A poisoned lock can only hold no engine or a complete one.
        let mut engine = self.engine.lock().unwrap_or_else(PoisonError::into_inner);
        let loaded = match engine.take() {
            Some(loaded) => loaded,
            None => NativeOcrEngine::load(&self.store)?,
        };
        engine.insert(loaded).extract_spans(image)
    }
}
