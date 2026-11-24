//! Which shells the window can offer (DESIGN.md 4.17.1, AC-145).
//!
//! `launch_items` is a pure function over a `LaunchEnv`, so the table of cases
//! (no pwsh, two WSL distributions, no `$SHELL`) runs on any machine. Looking
//! only asks the system where files are: no process is started.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    Windows,
    Linux,
}

/// What the probe needs to know about the machine.
pub trait LaunchEnv {
    fn os(&self) -> Os;
    /// Full path of `program` if it is on `PATH`.
    fn on_path(&self, program: &str) -> Option<PathBuf>;
    fn file_exists(&self, path: &Path) -> bool;
    /// An environment variable of the Serux process (`SHELL`, `ProgramFiles`).
    fn env_var(&self, name: &str) -> Option<String>;
    /// Names of the installed WSL distributions.
    fn wsl_distros(&self) -> Vec<String>;
}

/// One entry of the "local terminal" list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchItem {
    /// Stable across runs, so "restart the same item" and tests can name it.
    pub id: String,
    /// Default tab name, such as `Local pwsh`.
    pub label: String,
    pub program: String,
    pub args: Vec<String>,
}

/// Names WSL registers for its own helper distributions. They are not shells a
/// person can work in, so they are not offered.
const WSL_HELPER_DISTROS: [&str; 2] = ["docker-desktop", "docker-desktop-data"];

/// The shells found on this machine, in the order the window lists them.
/// Whatever is not found is left out; an empty list means nothing can start.
pub fn launch_items(env: &dyn LaunchEnv) -> Vec<LaunchItem> {
    match env.os() {
        Os::Windows => windows_items(env),
        Os::Linux => linux_items(env),
    }
}

fn item(id: &str, label: String, program: String, args: &[&str]) -> LaunchItem {
    LaunchItem {
        id: id.to_owned(),
        label,
        program,
        args: args.iter().map(|a| (*a).to_owned()).collect(),
    }
}

fn windows_items(env: &dyn LaunchEnv) -> Vec<LaunchItem> {
    let mut items = Vec::new();
    for (id, label, exe) in [
        ("pwsh", "Local pwsh", "pwsh.exe"),
        ("powershell", "Local powershell", "powershell.exe"),
        ("cmd", "Local cmd", "cmd.exe"),
    ] {
        if let Some(path) = env.on_path(exe) {
            let program = path.to_string_lossy().into_owned();
            items.push(item(id, label.to_owned(), program, &[]));
        }
    }
    items.extend(git_bash(env));
    items.extend(wsl_items(env));
    items
}

/// Git for Windows in its default place (spec Q2). A bash installed elsewhere
/// is not found: custom programs are not part of this version.
fn git_bash(env: &dyn LaunchEnv) -> Option<LaunchItem> {
    let root = env.env_var("ProgramFiles")?;
    // Built as text: this is a Windows path whatever platform the test runs on.
    let program = format!(r"{root}\Git\bin\bash.exe");
    env.file_exists(Path::new(&program)).then(|| {
        item(
            "git-bash",
            "Local Git Bash".to_owned(),
            program,
            &["--login", "-i"],
        )
    })
}

fn wsl_items(env: &dyn LaunchEnv) -> Vec<LaunchItem> {
    env.wsl_distros()
        .into_iter()
        .filter(|d| !WSL_HELPER_DISTROS.contains(&d.to_ascii_lowercase().as_str()))
        .map(|d| {
            item(
                &format!("wsl:{}", slug(&d)),
                format!("WSL ({d})"),
                "wsl.exe".to_owned(),
                &["-d", &d],
            )
        })
        .collect()
}

/// Lower case, with anything outside `a-z 0-9 . _ -` turned into `-`.
fn slug(name: &str) -> String {
    name.to_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '-'
            }
        })
        .collect()
}

/// `$SHELL` if it names a file that exists, else `/bin/bash`, else `/bin/sh`.
fn linux_items(env: &dyn LaunchEnv) -> Vec<LaunchItem> {
    let from_env = env.env_var("SHELL").filter(|s| !s.is_empty());
    let fallbacks = ["/bin/bash", "/bin/sh"].map(str::to_owned);
    from_env
        .into_iter()
        .chain(fallbacks)
        .find(|p| env.file_exists(Path::new(p)))
        .map(|program| {
            let name = program.rsplit('/').next().unwrap_or(&program).to_owned();
            item("shell", format!("Local {name}"), program, &[])
        })
        .into_iter()
        .collect()
}

/// The real machine.
pub struct SystemEnv;

impl LaunchEnv for SystemEnv {
    fn os(&self) -> Os {
        if cfg!(windows) {
            Os::Windows
        } else {
            Os::Linux
        }
    }

    fn on_path(&self, program: &str) -> Option<PathBuf> {
        let path = std::env::var_os("PATH")?;
        // `symlink_metadata` does not follow the link: the Microsoft Store puts
        // `pwsh.exe` on the path as an alias that cannot be opened as a file.
        std::env::split_paths(&path)
            .map(|dir| dir.join(program))
            .find(|p| std::fs::symlink_metadata(p).is_ok())
    }

    fn file_exists(&self, path: &Path) -> bool {
        path.is_file()
    }

    fn env_var(&self, name: &str) -> Option<String> {
        std::env::var(name).ok()
    }

    fn wsl_distros(&self) -> Vec<String> {
        let mut names = registry_distros();
        names.sort_by_key(|n| n.to_lowercase());
        names
    }
}

/// Distribution names under `HKCU\...\Lxss`. Reading the registry starts no
/// process, so listing never wakes WSL.
#[cfg(windows)]
fn registry_distros() -> Vec<String> {
    use windows_registry::CURRENT_USER;

    let Ok(root) = CURRENT_USER.open(r"Software\Microsoft\Windows\CurrentVersion\Lxss") else {
        return Vec::new();
    };
    let Ok(keys) = root.keys() else {
        return Vec::new();
    };
    keys.filter_map(|key| root.open(&key).ok()?.get_string("DistributionName").ok())
        .collect()
}

#[cfg(not(windows))]
fn registry_distros() -> Vec<String> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A machine described by data.
    #[derive(Default)]
    struct FakeEnv {
        linux: bool,
        path: Vec<&'static str>,
        files: Vec<&'static str>,
        vars: Vec<(&'static str, &'static str)>,
        distros: Vec<&'static str>,
    }

    impl LaunchEnv for FakeEnv {
        fn os(&self) -> Os {
            if self.linux {
                Os::Linux
            } else {
                Os::Windows
            }
        }
        fn on_path(&self, program: &str) -> Option<PathBuf> {
            self.path
                .contains(&program)
                .then(|| PathBuf::from(format!(r"C:\bin\{program}")))
        }
        fn file_exists(&self, path: &Path) -> bool {
            let text = path.to_string_lossy().replace('\\', "/");
            self.files.iter().any(|f| f.replace('\\', "/") == text)
        }
        fn env_var(&self, name: &str) -> Option<String> {
            self.vars
                .iter()
                .find(|(k, _)| *k == name)
                .map(|(_, v)| (*v).to_owned())
        }
        fn wsl_distros(&self) -> Vec<String> {
            self.distros.iter().map(|d| (*d).to_owned()).collect()
        }
    }

    fn ids(items: &[LaunchItem]) -> Vec<&str> {
        items.iter().map(|i| i.id.as_str()).collect()
    }

    fn labels(items: &[LaunchItem]) -> Vec<&str> {
        items.iter().map(|i| i.label.as_str()).collect()
    }

    fn windows() -> FakeEnv {
        FakeEnv {
            path: vec!["powershell.exe", "cmd.exe"],
            vars: vec![("ProgramFiles", r"C:\Program Files")],
            ..FakeEnv::default()
        }
    }

    #[test]
    fn without_pwsh_on_the_path_only_powershell_and_cmd_are_listed() {
        let items = launch_items(&windows());
        assert_eq!(ids(&items), ["powershell", "cmd"]);
        assert_eq!(labels(&items), ["Local powershell", "Local cmd"]);
    }

    #[test]
    fn pwsh_comes_first_when_it_is_on_the_path() {
        let mut env = windows();
        env.path.insert(0, "pwsh.exe");
        let items = launch_items(&env);
        assert_eq!(ids(&items), ["pwsh", "powershell", "cmd"]);
        assert_eq!(items[0].label, "Local pwsh");
        assert_eq!(items[0].program, r"C:\bin\pwsh.exe");
    }

    #[test]
    fn git_bash_is_listed_only_when_its_file_exists() {
        let mut env = windows();
        assert!(!ids(&launch_items(&env)).contains(&"git-bash"));
        env.files.push(r"C:\Program Files\Git\bin\bash.exe");
        let items = launch_items(&env);
        let git = items.iter().find(|i| i.id == "git-bash").expect("git bash");
        assert_eq!(git.label, "Local Git Bash");
        assert_eq!(git.program, r"C:\Program Files\Git\bin\bash.exe");
        assert_eq!(git.args, ["--login", "-i"]);
    }

    #[test]
    fn each_wsl_distribution_is_one_item_after_the_local_shells() {
        let mut env = windows();
        env.distros = vec!["Ubuntu-24.04", "Debian"];
        let items = launch_items(&env);
        assert_eq!(
            ids(&items),
            ["powershell", "cmd", "wsl:ubuntu-24.04", "wsl:debian"]
        );
        assert_eq!(items[2].label, "WSL (Ubuntu-24.04)");
        assert_eq!(items[2].program, "wsl.exe");
        assert_eq!(items[2].args, ["-d", "Ubuntu-24.04"]);
    }

    #[test]
    fn docker_desktop_distributions_are_not_shells() {
        let mut env = windows();
        env.distros = vec!["docker-desktop", "docker-desktop-data", "Ubuntu"];
        let items = launch_items(&env);
        assert_eq!(ids(&items), ["powershell", "cmd", "wsl:ubuntu"]);
    }

    #[test]
    fn the_real_machine_offers_at_least_one_shell_and_each_program_exists() {
        let items = launch_items(&SystemEnv);
        assert!(!items.is_empty(), "this machine lists no shell");
        for it in items.iter().filter(|i| !i.id.starts_with("wsl:")) {
            assert!(
                std::fs::symlink_metadata(&it.program).is_ok(),
                "{} does not exist: {}",
                it.id,
                it.program
            );
        }
    }

    #[test]
    fn a_missing_shell_is_not_listed() {
        let env = FakeEnv::default();
        assert!(launch_items(&env).is_empty());
    }

    fn ubuntu() -> FakeEnv {
        FakeEnv {
            linux: true,
            ..FakeEnv::default()
        }
    }

    #[test]
    fn ubuntu_offers_the_login_shell() {
        let mut env = ubuntu();
        env.vars = vec![("SHELL", "/usr/bin/zsh")];
        env.files = vec!["/usr/bin/zsh", "/bin/bash"];
        let items = launch_items(&env);
        assert_eq!(ids(&items), ["shell"]);
        assert_eq!(items[0].label, "Local zsh");
        assert_eq!(items[0].program, "/usr/bin/zsh");
    }

    #[test]
    fn ubuntu_with_an_empty_shell_variable_uses_bash() {
        let mut env = ubuntu();
        env.vars = vec![("SHELL", "")];
        env.files = vec!["/bin/bash", "/bin/sh"];
        let items = launch_items(&env);
        assert_eq!(items[0].program, "/bin/bash");
        assert_eq!(items[0].label, "Local bash");
    }

    #[test]
    fn ubuntu_with_a_shell_variable_that_points_nowhere_falls_back() {
        let mut env = ubuntu();
        env.vars = vec![("SHELL", "/usr/bin/gone")];
        env.files = vec!["/bin/sh"];
        let items = launch_items(&env);
        assert_eq!(ids(&items), ["shell"]);
        assert_eq!(items[0].program, "/bin/sh");
        assert_eq!(items[0].label, "Local sh");
    }

    #[test]
    fn ubuntu_without_any_shell_lists_nothing() {
        assert!(launch_items(&ubuntu()).is_empty());
    }
}
