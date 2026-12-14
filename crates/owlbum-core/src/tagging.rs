//! Tagging, "What's in it" (docs/07-tagging.md): the model catalogue, model
//! downloads and their checks, the runtime that runs the models, the queue
//! that tags the open album, and the results it stores.
//!
//! - [`tagger`]: the list of taggers the user builds, kept on this computer.
//! - [`catalogue`], [`vocabulary`]: what can be installed, compiled in.
//! - [`hosts`], [`download`], [`install`]: getting a model onto the disk
//!   and knowing it is sound.
//! - [`hf`], [`custom`], [`classify`], [`zeroshot`]: custom models from Hugging Face
//!   (search, the pinned entries the user added, and the classifier's
//!   labels and picture settings).
//! - [`licence`]: where a model's licence can be read.
//! - [`ort_fetch`]: downloading ONNX Runtime itself when it is missing.
//! - [`backend`]: the trait every model runner sits behind; [`onnx`] runs
//!   the real models, [`fake`] stands in for them in tests.
//! - [`results`]: turning raw model output into what is stored.
//! - [`store`]: the `tags`, `vectors` and `photo_labels` rows.
//! - [`runtime`]: the tagging thread, its queue and its status.
//! - [`tags`]: one photo's tags as the details panel shows them.
//! - [`meaning`]: search by meaning and its vector cache.
//! - [`service`]: everything above for one program: settings, the
//!   download thread, the runtime.

pub mod backend;
pub mod catalogue;
pub mod classify;
pub mod custom;
pub mod detect;
pub mod download;
pub mod fake;
pub mod hf;
pub mod hosts;
pub mod install;
pub mod licence;
pub mod local;
pub mod meaning;
pub mod onnx;
pub mod ort_fetch;
pub mod results;
pub mod runtime;
pub mod second_look;
pub mod service;
pub mod sface;
pub mod store;
pub mod tagger;
pub mod tags;
pub mod vocabulary;
pub mod yunet;
pub mod zeroshot;
