//! `docula ocr-models` and the OCR engine of `docula extract`.

use clap::{Args, Subcommand};
use docula::SpatialSpan;
use docula::ocr::native::ModelFile;
use docula::ocr::{ModelStore, NativeOcrEngine, OcrEngine, OcrError};
use image::RgbaImage;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

#[derive(Args, Debug)]
pub struct ModelsArgs {
    #[command(subcommand)]
    command: ModelsCommand,

    /// Model directory (default: $DOCULA_OCR_MODELS, or docula/ocr in the user's cache directory)
    #[arg(long, global = true)]
    dir: Option<PathBuf>,
}

#[derive(Subcommand, Debug)]
enum ModelsCommand {
    /// Downloads the OCR models and checks their SHA-256 (the only command that uses the network)
    Download,
    /// Checks that the models are installed and are the pinned files
    Verify,
}

pub fn store(dir: Option<PathBuf>) -> Result<ModelStore, OcrError> {
    dir.map_or_else(ModelStore::default_dir, |dir| Ok(ModelStore::new(dir)))
}

pub fn handle_models(args: ModelsArgs) -> Result<(), OcrError> {
    let store = store(args.dir)?;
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
