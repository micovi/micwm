//! Answers to client requests.

use micwm_core::{Command, Input, ObjectId, Pid, Target};
use micwm_ipc::{ErrorKind, ErrorReply, Listing, Reply, Request, Response, StatusView};

use super::{Daemon, Flow, convert};
use crate::log;
use crate::seams::{Desktop, SweepReason};
use crate::whoami;

type Answer = Result<Reply, ErrorReply>;

fn failure(kind: ErrorKind, message: impl Into<String>) -> ErrorReply {
    ErrorReply {
        kind,
        message: message.into(),
    }
}

impl<P: Desktop> Daemon<P> {
    /// Carries out a request. The response holds the revision after it.
    pub(super) fn answer(&mut self, request: Request) -> (Response, Flow) {
        let mut flow = Flow::Continue;
        let answer = match request {
            Request::Command { text } => self.command(&text),
            Request::Ls => Ok(Reply::Listing(self.listing())),
            Request::Inspect { target } => self.inspect(&target),
            Request::Whoami { pid } => self.whoami(Pid(pid)),
            Request::Events => Err(failure(
                ErrorKind::Internal,
                "events needs a connection that stays open",
            )),
            Request::Update { action, caller } => self.update(action, caller, None),
            Request::Sync => self.sync(),
            Request::Reload => self.reload(),
            Request::Status => Ok(Reply::Status(self.status())),
            Request::Stop => {
                self.shutdown();
                flow = Flow::Stop;
                Ok(Reply::Done)
            }
        };
        let revision = self.revision();
        let response = match answer {
            Ok(reply) => Response::ok(revision, reply),
            Err(error) => {
                log::debug(|| format!("request failed: {}", error.message));
                Response::error(revision, error.kind, error.message)
            }
        };
        (response, flow)
    }

    pub(super) fn update(
        &mut self,
        action: micwm_ipc::UpdateAction,
        caller: Option<u32>,
        offer: Option<String>,
    ) -> Answer {
        let revision = self.revision();
        let origin = crate::update::Origin::Running {
            caller,
            grant: self.platform.status().accessibility,
        };
        let Some(worker) = &mut self.updates else {
            return Err(failure(ErrorKind::Unsupported, "updates unavailable"));
        };
        worker
            .request(action, origin, offer, revision)
            .map_err(|e| failure(ErrorKind::InvalidState, e.to_string()))
    }

    fn command(&mut self, text: &str) -> Answer {
        let command: Command = text.parse().map_err(|error: micwm_core::ParseError| {
            failure(ErrorKind::Parse, error.to_string())
        })?;
        self.apply(Input::Command(command))
            .map_err(|error| convert::error(&error))?;
        Ok(Reply::Done)
    }

    fn listing(&self) -> Listing {
        Listing {
            windows: self.world.windows().iter().map(convert::window).collect(),
            workspaces: self
                .world
                .workspaces()
                .iter()
                .map(|view| convert::workspace(&self.world, view))
                .collect(),
            monitors: convert::monitors(&self.world),
        }
    }

    fn inspect(&self, text: &str) -> Answer {
        let target: Target = text.parse().map_err(|error: micwm_core::ParseError| {
            failure(ErrorKind::Parse, error.to_string())
        })?;
        let object = self
            .world
            .resolve(&target)
            .one(&target)
            .map_err(|error| convert::error(&error))?;
        let gone = || {
            failure(
                ErrorKind::UnknownTarget,
                format!("no match for target `{text}`"),
            )
        };
        match object {
            ObjectId::Window(id) => {
                let view = self.world.window(id).ok_or_else(gone)?;
                Ok(Reply::Window(convert::window(&view)))
            }
            ObjectId::Workspace(id) => {
                let view = self.world.workspace_by_id(id).ok_or_else(gone)?;
                Ok(Reply::Workspace(convert::workspace(&self.world, &view)))
            }
        }
    }

    fn whoami(&self, pid: Pid) -> Answer {
        let found = whoami::window_of_ancestor(pid, self.parents.as_ref(), |candidate| {
            self.world.window_of_pid(candidate)
        });
        let view = found.and_then(|id| self.world.window(id)).ok_or_else(|| {
            failure(
                ErrorKind::UnknownTarget,
                format!("no window belongs to process {pid} or its ancestors"),
            )
        })?;
        Ok(Reply::Window(convert::window(&view)))
    }

    /// Reads the monitors again and reconciles the model with the windows that exist.
    /// With a platform that lists windows in the background the answer goes out before
    /// the list is in; the model follows within the platform's sweep deadline.
    fn sync(&mut self) -> Answer {
        self.reread_monitors();
        self.sweep(SweepReason::Sync)
            .map_err(|error| convert::platform_error(&error))?;
        Ok(Reply::Done)
    }

    /// Loads the config again. A config with errors changes nothing: the old bindings,
    /// rules, and settings stay, and the error is returned and kept for `status`.
    fn reload(&mut self) -> Answer {
        match self.config.load() {
            Ok(config) => {
                self.config_error = None;
                self.hotkeys.invalidate();
                self.apply_logged(Input::ConfigLoaded(config));
                let policy = self.update_policy();
                if let Some(worker) = &mut self.updates {
                    worker.policy(policy);
                }
                Ok(Reply::Done)
            }
            Err(message) => {
                log::warn(&format!(
                    "config reload failed, keeping the old config: {message}"
                ));
                self.config_error = Some(message.clone());
                Err(failure(ErrorKind::Config, message))
            }
        }
    }

    fn status(&self) -> StatusView {
        let desktop = self.platform.status();
        StatusView {
            update_boot: self.update_boot,
            pid: std::process::id(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            mode: self.world.mode().to_owned(),
            accessibility: desktop.accessibility,
            locked: match self.world.lock() {
                micwm_core::LockState::Locked => true,
                micwm_core::LockState::Unlocked => false,
            },
            config_error: self.config_error.clone(),
            hotkey_error: self.hotkeys.error().map(str::to_owned),
            dry_run: desktop.dry_run,
            ax_timeouts: desktop.timeouts,
            ax_failures: desktop.failures,
            ax_recent_failures: self
                .platform
                .failures()
                .iter()
                .map(ToString::to_string)
                .collect(),
        }
    }
}
