pub mod error;
mod lines;
pub mod reconstruct;
mod regions;
pub mod segment;
mod sheet;
mod strip;

pub use error::ComposerError;
pub use reconstruct::{
    DocumentReconstructor, PairwiseAlignment, ReconstructedDocument, ReconstructionConfig,
    RegistrationMethod, StitchMode,
};
pub use regions::{DroppedRegions, Segmentation};
pub use segment::{
    MultiDocumentSegmenter, SegmentationConfig, SegmentedSubDocument, SubDocumentIdentity,
};
