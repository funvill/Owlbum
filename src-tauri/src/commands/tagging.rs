//! Tagging models, the queue and Regenerate (`tagging_`; docs/07-tagging.md,
//! "Commands and events").

use std::sync::{Arc, OnceLock};

use owlbum_core::appdata::AppData;
use owlbum_core::tagging::backend::{BackendFactory, StartError, TagBackend};
use owlbum_core::tagging::catalogue::Catalogue;
use owlbum_core::tagging::download::HttpFetch;
use owlbum_core::tagging::hf::HfSearch;
use owlbum_core::tagging::local::ProgramReply;
use owlbum_core::tagging::onnx::{self, OnnxBackend};
use owlbum_core::tagging::runtime::{Limits, Runtime as TagRuntime, TaggingProgress};
use owlbum_core::tagging::service::{
    DownloadProgress, ModelInfo, ModelPreview, ModelsState, RuntimeDownloadProgress, Tagging,
};
use owlbum_core::tagging::tagger::{TaggerDraft, TaggerList};
use owlbum_core::tagging::tags::PhotoTags;
use owlbum_core::{AppError, ErrorCode, text};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Runtime, State};
use ts_rs::TS;

use crate::commands::off_main;
use crate::events::TauriEmitter;
use crate::session::Session;
use crate::{area, command};

area! {
    prefix: "tagging",
    commands: [
        tagging_models,
        tagging_download,
        tagging_download_cancel,
        tagging_remove,
        tagging_taggers,
        tagging_tagger_add,
        tagging_tagger_update,
        tagging_tagger_remove,
        tagging_tagger_move,
        tagging_tagger_pause,
        tagging_tagger_meaning,
        tagging_program_test,
        tagging_status,
        tagging_pause,
        tagging_start,
        tagging_restart,
        tagging_retry_failed,
        tagging_focus,
        tagging_regenerate,
        tagging_rerun,
        tagging_runtime_download,
        tagging_runtime_download_cancel,
        tagging_hf_search,
        tagging_model_inspect,
        tagging_model_folder_inspect,
        tagging_model_folder_add,
        tagging_custom_add,
        tagging_custom_add_folder,
        tagging_licence_open,
    ],
    events: [TaggingProgress, DownloadProgress, RuntimeDownloadProgress],
}

/// The program's tagging, made the first time a command or an album needs
/// it (it sends events, so it needs the app).
#[derive(Default)]
pub struct TaggingState(OnceLock<Tagging>);

/// The program's tagging. None when the app data folder is not managed
/// (a shell test that did not give one).
pub fn tagging<R: Runtime>(app: &AppHandle<R>) -> Option<Tagging> {
    let state = app.try_state::<TaggingState>()?;
    let data = app.try_state::<AppData>()?;
    Some(
        state
            .0
            .get_or_init(|| {
                let emitter = Arc::new(TauriEmitter(app.clone()));
                // A library downloaded by `tagging_runtime_download` is
                // looked for here (docs/07, "Downloading the runtime").
                onnx::set_downloaded_dir(
                    data.dir()
                        .join(owlbum_core::tagging::ort_fetch::RUNTIME_DIR),
                );
                let factory: BackendFactory = Arc::new(|| {
                    OnnxBackend::new()
                        .map(|b| Box::new(b) as Box<dyn TagBackend>)
                        .map_err(|reason| StartError {
                            reason,
                            missing: !onnx::library_found(),
                        })
                });
                let runtime = TagRuntime::new(
                    factory,
                    data.dir().join("models"),
                    onnx::default_threads(),
                    emitter.clone(),
                    Limits::default(),
                );
                Tagging::new(
                    data.inner().clone(),
                    Catalogue::real(),
                    Arc::new(HttpFetch::new()),
                    emitter,
                    runtime,
                )
            })
            .clone(),
    )
}

/// Owlbum closes: the download is cancelled, the queue stops and the
/// models are unloaded. Nothing to do when tagging was never started.
pub fn shutdown<R: Runtime>(app: &AppHandle<R>) {
    if let Some(t) = app
        .try_state::<TaggingState>()
        .and_then(|s| s.0.get().cloned())
    {
        t.shutdown();
    }
}

fn need<R: Runtime>(app: &AppHandle<R>) -> Result<Tagging, AppError> {
    tagging(app).ok_or_else(|| AppError::internal(text::appdata::READING_SETTINGS))
}

/// `view_only` when the open album is view-only.
fn writable(session: &Session) -> Result<(), AppError> {
    let message = session
        .scanner()
        .and_then(|s| s.album().db().view_only_message());
    match message {
        Some(m) => Err(AppError::new(ErrorCode::ViewOnly, m)),
        None => Ok(()),
    }
}

/// `tagging_retry_failed`'s reply.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, TS)]
pub struct RetryCleared {
    /// Photos whose failed rows were deleted.
    pub cleared: u64,
}

command! {
    /// The models, their install state, the choice, and any download.
    pub async fn tagging_models<R: Runtime>(; app: AppHandle<R>) -> ModelsState {
        let t = need(&app)?;
        off_main(text::appdata::READING_SETTINGS, move || Ok(t.models())).await
    }
}

command! {
    /// Starts downloading a model; progress comes as `download_progress`.
    pub fn tagging_download<R: Runtime>(model: String; app: AppHandle<R>) -> () {
        need(&app)?.download(&model)
    }
}

command! {
    /// Stops the download; returns when it has stopped.
    pub async fn tagging_download_cancel<R: Runtime>(; app: AppHandle<R>) -> () {
        let t = need(&app)?;
        off_main(text::appdata::READING_SETTINGS, move || {
            t.cancel_download();
            Ok(())
        })
        .await
    }
}

command! {
    /// Deletes a model's files; the taggers that use it leave the list.
    pub async fn tagging_remove<R: Runtime>(model: String; app: AppHandle<R>) -> () {
        let t = need(&app)?;
        off_main(text::appdata::READING_SETTINGS, move || t.remove(&model)).await
    }
}

command! {
    /// The tagger list (docs/07-tagging.md, "Taggers"), and the tagger
    /// search by meaning uses.
    pub async fn tagging_taggers<R: Runtime>(; app: AppHandle<R>) -> TaggerList {
        let t = need(&app)?;
        off_main(text::appdata::READING_SETTINGS, move || Ok(t.taggers())).await
    }
}

command! {
    /// Adds a tagger at the end of the list. Errors: `tagger_invalid`.
    pub async fn tagging_tagger_add<R: Runtime>(tagger: TaggerDraft; app: AppHandle<R>) -> TaggerList {
        let t = need(&app)?;
        off_main(text::appdata::SAVING_SETTINGS, move || t.add_tagger(&tagger)).await
    }
}

command! {
    /// Changes a tagger's name, method, model or options; its id stays.
    /// Errors: `no_such_tagger`, `tagger_invalid`.
    pub async fn tagging_tagger_update<R: Runtime>(id: String, tagger: TaggerDraft; app: AppHandle<R>) -> TaggerList {
        let t = need(&app)?;
        off_main(text::appdata::SAVING_SETTINGS, move || t.update_tagger(&id, &tagger)).await
    }
}

command! {
    /// Drops a tagger from the list; album results are kept.
    /// Errors: `no_such_tagger`.
    pub async fn tagging_tagger_remove<R: Runtime>(id: String; app: AppHandle<R>) -> TaggerList {
        let t = need(&app)?;
        off_main(text::appdata::SAVING_SETTINGS, move || t.remove_tagger(&id)).await
    }
}

command! {
    /// Moves a tagger to place `to` (0 is first). Errors: `no_such_tagger`.
    pub async fn tagging_tagger_move<R: Runtime>(id: String, to: u32; app: AppHandle<R>) -> TaggerList {
        let t = need(&app)?;
        off_main(text::appdata::SAVING_SETTINGS, move || t.move_tagger(&id, to as usize)).await
    }
}

command! {
    /// Pauses or resumes one tagger; saved. Errors: `no_such_tagger`.
    pub async fn tagging_tagger_pause<R: Runtime>(id: String, paused: bool; app: AppHandle<R>) -> TaggerList {
        let t = need(&app)?;
        off_main(text::appdata::SAVING_SETTINGS, move || t.pause_tagger(&id, paused)).await
    }
}

command! {
    /// The tagger search by meaning uses; null for the first that can.
    /// Errors: `no_such_tagger`, `tagger_invalid`.
    pub async fn tagging_tagger_meaning<R: Runtime>(id: Option<String>; app: AppHandle<R>) -> TaggerList {
        let t = need(&app)?;
        off_main(text::appdata::SAVING_SETTINGS, move || t.set_meaning(id.as_deref())).await
    }
}

command! {
    /// "Test on this photo" (docs/07-tagging.md, "Local program"): runs a
    /// Local program tagger as given, not yet saved, on one photo of the
    /// open album and answers its reply. Writes nothing. Errors:
    /// `tagger_invalid`, `photo_not_found`, `program_failed`.
    pub async fn tagging_program_test<R: Runtime>(id: i64, tagger: TaggerDraft; app: AppHandle<R>) -> ProgramReply {
        let t = need(&app)?;
        off_main(text::appdata::READING_SETTINGS, move || t.test_program(id, &tagger)).await
    }
}

command! {
    /// The `tagging_progress` payload, for when the page loads.
    pub fn tagging_status<R: Runtime>(; app: AppHandle<R>) -> TaggingProgress {
        Ok(need(&app)?.runtime().status())
    }
}

command! {
    /// Pauses or resumes the queue. Never saved.
    pub fn tagging_pause<R: Runtime>(paused: bool; app: AppHandle<R>, session: State<'_, Session>) -> () {
        writable(&session)?;
        need(&app)?.runtime().pause(paused);
        Ok(())
    }
}

command! {
    /// Start tagging: the queue tags the open album until it closes, and
    /// the pause is cleared. Nothing is tagged before (#299).
    pub fn tagging_start<R: Runtime>(; app: AppHandle<R>, session: State<'_, Session>) -> () {
        writable(&session)?;
        need(&app)?.runtime().start();
        Ok(())
    }
}

command! {
    /// Try again: clears the problem, the not-working set and the loss
    /// counts, and starts the queue (it counts as Start tagging).
    pub fn tagging_restart<R: Runtime>(; app: AppHandle<R>, session: State<'_, Session>) -> () {
        writable(&session)?;
        let t = need(&app)?;
        t.runtime().restart();
        t.runtime().start();
        Ok(())
    }
}

command! {
    /// Try failed photos again (it counts as Start tagging).
    pub async fn tagging_retry_failed<R: Runtime>(; app: AppHandle<R>, session: State<'_, Session>) -> RetryCleared {
        writable(&session)?;
        let t = need(&app)?;
        off_main(text::album::WRITING_DATABASE, move || {
            let cleared = t.runtime().retry_failed()?;
            t.runtime().start();
            Ok(RetryCleared { cleared })
        })
        .await
    }
}

command! {
    /// The photos to tag first: the selected one, then those on screen.
    pub fn tagging_focus<R: Runtime>(ids: Vec<i64>; app: AppHandle<R>) -> () {
        need(&app)?.runtime().focus(&ids);
        Ok(())
    }
}

command! {
    /// A new description for one photo (docs/07-tagging.md, "Regenerate"),
    /// from the describe tagger `tagger` (null: the first). Answers the
    /// photo's new tags; on every error the old sentence stays.
    pub async fn tagging_regenerate<R: Runtime>(id: i64, tagger: Option<String>; app: AppHandle<R>, session: State<'_, Session>) -> PhotoTags {
        writable(&session)?;
        let (scanner, _) = session.queries()?;
        let t = need(&app)?;
        off_main(text::album::WRITING_DATABASE, move || {
            t.regenerate(scanner.album(), id, tagger.as_deref())
        })
        .await
    }
}

command! {
    /// Run the named tagger on one photo, replacing its complete result.
    pub async fn tagging_rerun<R: Runtime>(id: i64, tagger: String; app: AppHandle<R>, session: State<'_, Session>) -> PhotoTags {
        writable(&session)?;
        let (scanner, _) = session.queries()?;
        let t = need(&app)?;
        off_main(text::album::WRITING_DATABASE, move || t.rerun(scanner.album(), id, &tagger)).await
    }
}

command! {
    /// Downloads ONNX Runtime into the app data folder when it is missing
    /// (docs/07-tagging.md, "Downloading the runtime"), after the user
    /// asked; progress comes as `runtime_download_progress`, and tagging
    /// starts again when it is in place. Errors: `download_busy`.
    pub fn tagging_runtime_download<R: Runtime>(; app: AppHandle<R>) -> () {
        need(&app)?.download_runtime()
    }
}

command! {
    /// Stops the runtime download; returns when it has stopped.
    pub async fn tagging_runtime_download_cancel<R: Runtime>(; app: AppHandle<R>) -> () {
        let t = need(&app)?;
        off_main(text::appdata::READING_SETTINGS, move || {
            t.cancel_runtime_download();
            Ok(())
        })
        .await
    }
}

command! {
    /// Searches Hugging Face for image classifiers (docs/07-tagging.md,
    /// "Custom models"), each with why Owlbum cannot run it, if it cannot.
    /// Errors: `hf_search_failed`.
    pub async fn tagging_hf_search<R: Runtime>(query: String; app: AppHandle<R>) -> HfSearch {
        let t = need(&app)?;
        off_main(text::appdata::READING_SETTINGS, move || t.search_models(&query)).await
    }
}

command! {
    /// Inspects a pasted Hugging Face model link. Reads only metadata and
    /// small settings files, and returns its inferred method and pins.
    pub async fn tagging_model_inspect<R: Runtime>(source: String; app: AppHandle<R>) -> ModelPreview {
        let t = need(&app)?;
        off_main(text::appdata::READING_SETTINGS, move || t.inspect_model(&source)).await
    }
}

command! {
    /// Choose a local folder and inspect it without copying its files.
    pub async fn tagging_model_folder_inspect<R: Runtime>(; app: AppHandle<R>) -> Option<ModelPreview> {
        let t = need(&app)?;
        let desktop = crate::commands::file::desktop(&app)?;
        off_main(text::appdata::READING_SETTINGS, move || {
            let Some(folder) = desktop.pick_folder(text::tagging::LOCAL_PICK_TITLE, None) else { return Ok(None); };
            t.inspect_model_folder(&folder).map(Some)
        }).await
    }
}

command! {
    /// Copy and register the local model after Add Model confirmation.
    pub async fn tagging_model_folder_add<R: Runtime>(folder: String, revision: String; app: AppHandle<R>) -> ModelInfo {
        let t = need(&app)?;
        off_main(text::appdata::READING_SETTINGS, move || t.add_inspected_folder(std::path::Path::new(&folder), &revision)).await
    }
}

command! {
    /// Adds a model from Hugging Face to the species models, pinned at the
    /// commit the search saw; it is then downloaded with
    /// `tagging_download`. Errors: `model_not_usable`.
    pub async fn tagging_custom_add<R: Runtime>(repo: String, revision: String; app: AppHandle<R>) -> ModelInfo {
        let t = need(&app)?;
        off_main(text::appdata::READING_SETTINGS, move || t.add_model(&repo, &revision)).await
    }
}

command! {
    /// Adds a model from a folder on this computer (issue 310): opens the
    /// native folder picker, then checks the folder and copies its files
    /// into the models folder. Answers the model, ready to use, or null
    /// when the picker was cancelled. Errors: `model_not_usable`.
    pub async fn tagging_custom_add_folder<R: Runtime>(; app: AppHandle<R>) -> Option<ModelInfo> {
        let t = need(&app)?;
        let desktop = crate::commands::file::desktop(&app)?;
        off_main(text::appdata::READING_SETTINGS, move || {
            let Some(folder) = desktop.pick_folder(text::tagging::LOCAL_PICK_TITLE, None) else {
                return Ok(None);
            };
            t.add_folder(&folder).map(Some)
        })
        .await
    }
}

command! {
    /// Opens a licence's text in the user's browser (docs/07-tagging.md,
    /// "Licences"; issue 329): the page gives the licence's name and the
    /// model's repository, never an address. Errors: `model_not_usable`
    /// when neither says where the text is.
    pub fn tagging_licence_open<R: Runtime>(licence: String, repo: String; app: AppHandle<R>) -> () {
        let url = owlbum_core::tagging::licence::address(&licence, &repo)
            .ok_or_else(|| AppError::new(ErrorCode::ModelNotUsable, text::tagging::LICENCE_NO_TEXT))?;
        crate::commands::app::open_address(&app, &url)
    }
}
