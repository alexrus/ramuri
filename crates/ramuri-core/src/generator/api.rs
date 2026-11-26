//! The generator's `Core` methods.

use crate::generator::detect::{detect, GeneratorAvailability};
use crate::generator::prompt::collect_prompt;
use crate::generator::run::{self, Cli};
use crate::ids::RepoId;
use crate::runtime::events::{CoreEvent, GenFailKind, GenPhase, GeneratorJobEvent, JobId};
use crate::runtime::runner::{next_job_id, RunError};
use crate::runtime::Core;
use crate::settings::CommitGenerator;

impl Core {
    /// Which generator CLIs are on `PATH`, as found at start or by the last
    /// [`Self::refresh_generators`].
    pub fn detect_generators(&self) -> GeneratorAvailability {
        self.generators_cached()
    }

    /// Looks the generator CLIs up again (e.g. when Settings opens).
    pub fn refresh_generators(&self) -> GeneratorAvailability {
        let found = detect(self.env());
        self.set_generators_cached(found.clone());
        found
    }

    /// Starts generating a commit message for the repo's staged changes
    /// (`amend`: for amending HEAD) with the CLI chosen in Settings. Returns
    /// the job id at once; the outcome comes as `GeneratorJob` events. No
    /// generator set, or its CLI not on `PATH`: only `Failed { NotFound }`.
    /// `RunError::RepoRemoved` for an unknown repo; prompt git failures
    /// surface as `RunError::Spawn`.
    pub fn generate_commit_message(&self, id: RepoId, amend: bool) -> Result<JobId, RunError> {
        let h = self.handle(id).ok_or(RunError::RepoRemoved)?;
        let settings = self.settings_now();
        let (name, model) = match settings.generator {
            CommitGenerator::None => return Ok(self.not_found(id, "no generator is set")),
            CommitGenerator::Claude => ("claude", settings.generator_model.claude),
            CommitGenerator::Codex => ("codex", settings.generator_model.codex),
        };
        // Looked up per click: the CLI may have been installed or removed
        // since the cached detection.
        let Some(path) = self.env().find_executable(name) else {
            return Ok(self.not_found(id, &format!("{name} was not found on PATH")));
        };
        let got = self
            .block_on(h.query(move |ctx| (ctx.root.to_path_buf(), collect_prompt(ctx, amend))))?;
        let (root, prompt) = got.value;
        let prompt = prompt.map_err(RunError::Spawn)?;
        let cli = Cli {
            kind: settings.generator,
            path,
            model,
        };
        let tuning = self.tuning();
        let _rt = self.enter_runtime();
        Ok(run::start(
            &self.gen_registry(),
            self.sink(),
            self.env(),
            &root,
            id,
            cli,
            prompt,
            tuning.generator_timeout,
            tuning.cancel_grace,
        ))
    }

    /// Cancels the generation with this id. Unknown id: no-op.
    pub fn cancel_generation(&self, job_id: JobId) {
        self.gen_registry().cancel(job_id);
    }

    /// Emits a lone `Failed { NotFound }` for a new job id.
    fn not_found(&self, repo_id: RepoId, why: &str) -> JobId {
        let job_id = next_job_id();
        self.sink().emit(CoreEvent::GeneratorJob(GeneratorJobEvent {
            job_id,
            repo_id,
            phase: GenPhase::Failed {
                kind: GenFailKind::NotFound,
                stderr: why.to_owned(),
            },
        }));
        job_id
    }
}
