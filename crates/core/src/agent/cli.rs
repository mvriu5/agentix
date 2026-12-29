//! Finds the CLIs and explains their errors.

use super::process::capture;
use super::{Provider, Status};
use serde_json::Value;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;
use std::{env, io};

impl Provider {
    pub(super) fn executable(self) -> Option<PathBuf> {
        #[cfg(windows)]
        if self == Provider::Codex
            && let Some(path) = desktop_codex()
        {
            return Some(path);
        }
        let name = match self {
            Provider::Claude => "claude",
            Provider::Codex => "codex",
        };
        let mut folders: Vec<PathBuf> = dirs::home_dir()
            .map(|home| home.join(".local/bin"))
            .into_iter()
            .collect();
        folders.extend(
            env::var_os("PATH")
                .iter()
                .flat_map(env::split_paths)
                .filter(|path| path.is_absolute()),
        );
        // Usable right after an installation, before a new PATH reaches this process.
        #[cfg(target_os = "macos")]
        folders.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
        #[cfg(windows)]
        folders.extend(dirs::data_local_dir().map(|dir| dir.join("Microsoft/WinGet/Links")));
        #[cfg(windows)]
        folders.extend(dirs::data_dir().map(|dir| dir.join("npm")));
        folders.iter().find_map(|folder| {
            let path = folder.join(format!("{name}{}", env::consts::EXE_SUFFIX));
            if path.is_file() {
                return Some(path);
            }
            #[cfg(windows)]
            if self == Provider::Codex {
                return npm_codex(folder);
            }
            None
        })
    }

    /// A command that uses the subscription instead of API keys from the environment.
    pub(super) fn command(self) -> Option<Command> {
        let mut command = Command::new(self.executable()?);
        // Finder launches without the shell's PATH. npm wrappers also need node.
        #[cfg(target_os = "macos")]
        if let Some(mut path) = env::var_os("PATH") {
            path.push(":/opt/homebrew/bin:/usr/local/bin");
            command.env("PATH", path);
        }
        for (key, _) in env::vars_os() {
            let name = key.to_string_lossy().to_ascii_uppercase();
            // CLAUDE_CODE_… is also set when Agentix is started from within Claude Code.
            let inherited = name == "CLAUDECODE"
                || name.starts_with("CLAUDE_CODE_") && name != "CLAUDE_CODE_GIT_BASH_PATH";
            if inherited
                || name.starts_with("ANTHROPIC_")
                || name.starts_with("OPENAI_")
                || matches!(name.as_str(), "CODEX_API_KEY" | "GH_TOKEN" | "GITHUB_TOKEN")
            {
                command.env_remove(key);
            }
        }
        Some(command)
    }

    /// Finds the CLI and checks the sign-in. Blocks for up to some seconds.
    pub fn status(self) -> Status {
        let run = |args: &[&str]| {
            self.command()
                .map(|mut command| capture(command.args(args), Duration::from_secs(20)))
        };
        let Some(version) = run(&["--version"]) else {
            return Status::Missing;
        };
        let version = match version {
            // "2.1.339 (Claude Code)" or "codex-cli 0.180.0"
            Ok((true, out, _)) => out
                .split_whitespace()
                .find(|word| word.starts_with(|c: char| c.is_ascii_digit()))
                .unwrap_or_default()
                .to_owned(),
            Ok((_, out, err)) => {
                return Status::Broken(
                    self.explain(&(out + &err))
                        .unwrap_or_else(|| self.does_not_start()),
                );
            }
            Err(_) => return Status::Broken(self.does_not_start()),
        };
        let login = match self {
            Provider::Claude => run(&["auth", "status"]),
            Provider::Codex => run(&["login", "status"]),
        };
        match login {
            Some(Ok((_, out, err))) => self.login(&out, &err, version),
            _ => Status::Broken(self.does_not_start()),
        }
    }

    fn login(self, out: &str, err: &str, version: String) -> Status {
        let signed_in = match self {
            Provider::Claude => serde_json::from_str::<Value>(out)
                .ok()
                .and_then(|v| v["loggedIn"].as_bool()),
            Provider::Codex => out.lines().chain(err.lines()).find_map(|line| {
                let line = line.trim().to_ascii_lowercase();
                if line.starts_with("logged in") {
                    Some(true)
                } else {
                    line.starts_with("not logged in").then_some(false)
                }
            }),
        };
        match signed_in {
            Some(true) => Status::Ready { version },
            Some(false) => Status::SignedOut,
            None => Status::Broken(
                self.explain(&format!("{out}\n{err}"))
                    .unwrap_or_else(|| self.does_not_start()),
            ),
        }
    }

    fn does_not_start(self) -> String {
        format!(
            "{} startet nicht richtig. Aktualisiere die Installation und versuche es erneut.",
            self.cli()
        )
    }

    fn cli(self) -> &'static str {
        match self {
            Provider::Claude => "Claude Code",
            Provider::Codex => "Codex",
        }
    }

    pub(super) fn missing(self) -> String {
        format!("{} ist nicht installiert.", self.cli())
    }

    pub(super) fn start_failed(self, error: &io::Error) -> String {
        match error.kind() {
            io::ErrorKind::PermissionDenied => format!(
                "{} darf nicht gestartet werden. Prüfe die Zugriffsrechte.",
                self.cli()
            ),
            _ => format!("{} konnte nicht gestartet werden.", self.cli()),
        }
    }

    pub(super) fn unknown_error(self) -> String {
        format!(
            "{} hat die Antwort abgebrochen. Versuche es noch einmal.",
            self.name()
        )
    }

    /// Turns raw output into a message for the user. The output itself is never
    /// shown because it can contain paths, file contents or credentials.
    pub(super) fn explain(self, raw: &str) -> Option<String> {
        let raw = raw.to_ascii_lowercase();
        let has = |words: &[&str]| words.iter().any(|word| raw.contains(word));
        let name = self.name();
        Some(if has(&["config.toml", "error loading config"]) {
            format!(
                "{} kann seine Konfiguration nicht lesen, meist weil die Installation veraltet ist. Aktualisiere sie.",
                self.cli()
            )
        } else if has(&[
            "usage limit",
            "usagelimit",
            "rate limit",
            "rate_limit",
            "ratelimit",
            "hit your limit",
            "limit reached",
            "spendlimit",
            "quota",
            "429",
        ]) {
            format!(
                "Das Nutzungslimit von {name} ist erreicht. Versuche es später oder wechsle den Agenten."
            )
        } else if has(&[
            "not logged in",
            "please run /login",
            "unauthorized",
            "authentication",
            "invalid api key",
            "token expired",
            "token has expired",
            "401",
        ]) {
            let login = match self {
                Provider::Claude => "claude auth login",
                Provider::Codex => "codex login",
            };
            format!("{name} ist nicht angemeldet. Führe im Terminal „{login}“ aus.")
        } else if has(&[
            "model_not_found",
            "modelnotfound",
            "unknown model",
            "unsupported model",
            "issue with the selected model",
            "model is not",
            "model does not exist",
            "not supported when using codex",
        ]) {
            format!("Dieses Modell ist bei {name} nicht verfügbar. Wähle ein anderes.")
        } else if has(&[
            "context_length",
            "contextwindow",
            "context window",
            "prompt is too long",
            "too many input tokens",
        ]) {
            "Die Unterhaltung ist zu lang geworden. Beginne eine neue Leinwand.".into()
        } else if has(&[
            "unknown option",
            "unexpected argument",
            "unknown variant",
            "method not found",
            "invalid params",
        ]) {
            format!(
                "Diese Version von {} passt nicht zu Agentix. Aktualisiere sie.",
                self.cli()
            )
        } else if has(&[
            "overloaded",
            "service unavailable",
            "internalservererror",
            "internal server error",
            "502",
            "503",
            "529",
        ]) {
            format!("{name} ist gerade überlastet. Versuche es gleich noch einmal.")
        } else if has(&[
            "timed out",
            "timeout",
            "network error",
            "connection",
            "disconnected",
            "econnre",
            "enotfound",
            "unable to connect",
            "fetch failed",
            "dns error",
        ]) {
            format!("Keine Verbindung zu {name}. Prüfe das Internet.")
        } else {
            return None;
        })
    }
}

/// The desktop app ships a newer Codex than npm. Its folder changes with every
/// update and cannot be listed, so Windows has to be asked.
#[cfg(windows)]
fn desktop_codex() -> Option<PathBuf> {
    static FOUND: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);
    let mut found = FOUND.lock().unwrap_or_else(|error| error.into_inner());
    if found.as_ref().is_none_or(|path| !path.is_file()) {
        let powershell = PathBuf::from(env::var_os("SystemRoot")?)
            .join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
        let script = "[Console]::OutputEncoding=[Text.Encoding]::UTF8; (Get-AppxPackage -Name OpenAI.Codex).InstallLocation";
        let mut command = Command::new(powershell);
        command.args(["-NoProfile", "-NonInteractive", "-Command", script]);
        let (_, folder, _) = capture(&mut command, Duration::from_secs(10)).ok()?;
        *found = Some(PathBuf::from(folder.trim()).join(r"app\resources\codex.exe"))
            .filter(|path| path.is_absolute() && path.is_file());
    }
    found.clone()
}

/// npm only puts a script on PATH. The program is inside the package.
#[cfg(windows)]
fn npm_codex(folder: &std::path::Path) -> Option<PathBuf> {
    let (arch, short) = if cfg!(target_arch = "aarch64") {
        ("aarch64", "arm64")
    } else {
        ("x86_64", "x64")
    };
    let package = folder.join("node_modules/@openai/codex");
    [
        package.join(format!("node_modules/@openai/codex-win32-{short}")),
        package,
    ]
    .map(|base| base.join(format!("vendor/{arch}-pc-windows-msvc/codex/codex.exe")))
    .into_iter()
    .find(|path| path.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_sign_in() {
        let ready = Status::Ready {
            version: "1".into(),
        };
        let login = |provider: Provider, out: &str, err: &str| provider.login(out, err, "1".into());
        assert_eq!(login(Provider::Claude, r#"{"loggedIn": true}"#, ""), ready);
        assert_eq!(
            login(Provider::Claude, r#"{"loggedIn": false}"#, ""),
            Status::SignedOut
        );
        assert_eq!(login(Provider::Codex, "", "Logged in using ChatGPT"), ready);
        assert_eq!(
            login(Provider::Codex, "", "Not logged in"),
            Status::SignedOut
        );
        let Status::Broken(message) =
            login(Provider::Codex, "", "Error loading config.toml: private")
        else {
            panic!()
        };
        assert!(message.contains("veraltet") && !message.contains("private"));
    }
}
