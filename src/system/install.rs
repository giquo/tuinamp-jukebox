//! How this Tuinamp was installed, worked out from where it runs, and
//! `tuinamp update`, which updates it that same way:
//!
//! - get.sh (`~/.local/bin`, Termux's `$PREFIX/bin`, any other `…/bin`):
//!   get.sh again, into the same folder. It checks the download.
//! - The .deb or .rpm (`/usr/bin`, known to dpkg or rpm): the new package,
//!   checked against the release's `SHA256SUMS`, then `sudo apt install` or
//!   `sudo dnf install`.
//! - The AppImage: the new one, checked, in place of this one.
//! - Cargo's folder (`~/.cargo/bin`): get.sh too, which puts the built
//!   binary there, where there is one (Linux, Termux); building takes long
//!   on a phone or a small laptop. Elsewhere `cargo install tuinamp`.
//! - winget: it says to run `winget upgrade`; the ZIP, where to get it.
//!
//! The About tab and the status line say to run `tuinamp update` (or the
//! winget line), so nobody has to remember how they installed it.

use std::{
    env,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use crate::system::update;

/// Where releases are downloaded from.
const DOWNLOADS: &str = "https://github.com/giquo/tuinamp-jukebox/releases/download";
/// get.sh, as on the master branch.
const GET_SH: &str = "https://raw.githubusercontent.com/giquo/tuinamp-jukebox/master/get.sh";

#[derive(Clone, Debug, PartialEq)]
pub enum Method {
    /// get.sh, into this prefix (the folder over `bin`).
    Script(PathBuf),
    Deb,
    Rpm,
    /// The AppImage file, to replace.
    AppImage(PathBuf),
    Cargo,
    Winget,
    /// The Windows ZIP, a build from source…: nothing to update it with.
    Other,
}

/// What to run to update this Tuinamp (see `Method::command`), worked
/// out once.
pub fn update_command() -> &'static str {
    static COMMAND: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
    COMMAND.get_or_init(|| detect().command())
}

/// How the running Tuinamp was installed.
pub fn detect() -> Method {
    let exe = env::current_exe().ok().and_then(|p| p.canonicalize().ok());
    let appimage = env::var_os("APPIMAGE").map(PathBuf::from);
    let cargo_bin = env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| dirs::home_dir().map(|h| h.join(".cargo")))
        .map(|c| c.join("bin"));
    let owned_by = |tool: &str, args: &[&str]| {
        Command::new(tool)
            .args(args)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    };
    of(exe.as_deref(), appimage, cargo_bin.as_deref(), cfg!(windows), owned_by)
}

/// `detect`, given what it looks at: the executable's path, `$APPIMAGE`,
/// cargo's bin folder, whether it's Windows, and a way to ask a package
/// tool whether it owns a file.
fn of(
    exe: Option<&Path>,
    appimage: Option<PathBuf>,
    cargo_bin: Option<&Path>,
    windows: bool,
    owned_by: impl Fn(&str, &[&str]) -> bool,
) -> Method {
    if let Some(file) = appimage {
        return Method::AppImage(file);
    }
    let Some(exe) = exe else { return Method::Other };
    let dir = exe.parent();
    if windows {
        // winget keeps what it installs under …\Microsoft\WinGet\Packages.
        let winget = exe.to_string_lossy().to_lowercase().contains("\\winget\\");
        return if winget { Method::Winget } else { Method::Other };
    }
    if cargo_bin.is_some() && dir == cargo_bin {
        return Method::Cargo;
    }
    if dir == Some(Path::new("/usr/bin")) {
        let file = exe.to_string_lossy();
        return if owned_by("dpkg", &["-S", &file]) {
            Method::Deb
        } else if owned_by("rpm", &["-qf", &file]) {
            Method::Rpm
        } else {
            Method::Other
        };
    }
    // get.sh puts it in <prefix>/bin. Anything else (a build in target/)
    // it didn't install.
    match dir {
        Some(bin) if bin.file_name().is_some_and(|n| n == "bin") => {
            bin.parent().map_or(Method::Other, |p| Method::Script(p.to_path_buf()))
        }
        _ => Method::Other,
    }
}

impl Method {
    /// What to run to update, for the About tab and the status line.
    pub fn command(&self) -> &'static str {
        match self {
            Method::Winget => "winget upgrade giquo.Tuinamp",
            Method::Other => update::RELEASES,
            _ => "tuinamp update",
        }
    }
}

/// `tuinamp update`: to the latest release, the way it was installed.
pub fn run() -> Result<(), String> {
    let method = detect();
    match method {
        Method::Winget => return Err("Installed with winget: run  winget upgrade giquo.Tuinamp".into()),
        Method::Other => {
            return Err(format!("This Tuinamp wasn't installed in a way it can update. Get it from https://{}", update::RELEASES))
        }
        _ => {}
    }
    eprintln!("Tuinamp {}: asking GitHub for the latest release…", update::CURRENT);
    let latest = update::fetch()?;
    if !update::newer(&latest, update::CURRENT) {
        eprintln!("It's up to date.");
        return Ok(());
    }
    eprintln!("Tuinamp {latest} is out.");
    match method {
        Method::Script(prefix) => script(&prefix),
        // ~/.cargo, the folder over its bin.
        Method::Cargo if prebuilt() => match env::current_exe().ok().as_deref().and_then(Path::parent).and_then(Path::parent) {
            Some(prefix) => script(prefix),
            None => cargo_install(),
        },
        Method::Cargo => cargo_install(),
        Method::Deb => package(&latest, &deb_name(&latest)?, &["apt", "install", "-y"]),
        Method::Rpm => package(&latest, &rpm_name(&latest)?, &["dnf", "install", "-y"]),
        Method::AppImage(file) => appimage(&latest, &file),
        Method::Winget | Method::Other => unreachable!(),
    }
}

/// Whether `prefix` is one of the folders get.sh chooses between by itself:
/// `~/.local`, cargo's, or Termux's `$PREFIX`.
fn own(prefix: &Path) -> bool {
    let cargo = env::var_os("CARGO_HOME").map(PathBuf::from).or_else(|| dirs::home_dir().map(|h| h.join(".cargo")));
    let usual = if cfg!(target_os = "android") {
        env::var_os("PREFIX").map(PathBuf::from)
    } else {
        dirs::home_dir().map(|h| h.join(".local"))
    };
    [cargo, usual].into_iter().flatten().any(|p| p == prefix)
}

/// Whether the releases have a binary for this system, as get.sh takes it.
fn prebuilt() -> bool {
    let linux = cfg!(all(target_os = "linux", target_env = "gnu", any(target_arch = "x86_64", target_arch = "aarch64")));
    let android = cfg!(all(target_os = "android", any(target_arch = "aarch64", target_arch = "arm")));
    linux || android
}

fn cargo_install() -> Result<(), String> {
    run_cmd(Command::new("cargo").args(["install", "--locked", "tuinamp"]))
}

/// get.sh again. In the user's own folders it chooses where (and leaves
/// one copy); elsewhere, into the same prefix, with sudo if this user
/// can't write there.
fn script(prefix: &Path) -> Result<(), String> {
    let line = if own(prefix) {
        format!("curl -fsSL {GET_SH} | sh")
    } else {
        let sudo = if writable(&prefix.join("bin")) { "" } else { "sudo " };
        let prefix = prefix.to_string_lossy().replace('\'', r"'\''");
        format!("curl -fsSL {GET_SH} | {sudo}sh -s -- --prefix '{prefix}'")
    };
    eprintln!("Running: {line}");
    run_cmd(Command::new("sh").args(["-c", &line]))
}

fn writable(dir: &Path) -> bool {
    let probe = dir.join(".tuinamp-update-probe");
    let ok = std::fs::write(&probe, b"").is_ok();
    let _ = std::fs::remove_file(&probe);
    ok
}

fn deb_name(version: &str) -> Result<String, String> {
    let arch = match env::consts::ARCH {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        a => return Err(format!("There's no .deb for {a}")),
    };
    Ok(format!("tuinamp_{version}-1_{arch}.deb"))
}

fn rpm_name(version: &str) -> Result<String, String> {
    match env::consts::ARCH {
        a @ ("x86_64" | "aarch64") => Ok(format!("tuinamp-{version}-1.{a}.rpm")),
        a => Err(format!("There's no .rpm for {a}")),
    }
}

/// The release's `name`, downloaded into a temporary folder and checked
/// against its SHA256SUMS. Returns the folder (deleted when dropped) and
/// the file.
fn download(version: &str, name: &str) -> Result<(TempDir, PathBuf), String> {
    let dir = TempDir::new()?;
    let base = format!("{DOWNLOADS}/v{version}");
    let file = dir.0.join(name);
    let sums = dir.0.join("SHA256SUMS");
    eprintln!("Downloading {name}…");
    run_cmd(Command::new("curl").args(["-fL", "--progress-bar", "-o"]).arg(&file).arg(format!("{base}/{name}")))?;
    run_cmd(Command::new("curl").args(["-fsSL", "-o"]).arg(&sums).arg(format!("{base}/SHA256SUMS")))?;
    let sums = std::fs::read_to_string(&sums).map_err(|e| e.to_string())?;
    let want = expected_sum(&sums, name).ok_or_else(|| format!("{name} isn't in SHA256SUMS"))?;
    let out = Command::new("sha256sum").arg(&file).output().map_err(|e| format!("sha256sum: {e}"))?;
    let got = String::from_utf8_lossy(&out.stdout);
    if got.split_whitespace().next() != Some(want) {
        return Err("The download doesn't match its checksum; nothing was changed.".into());
    }
    Ok((dir, file))
}

/// The checksum SHA256SUMS gives for `name` (`sha256sum`'s format).
fn expected_sum<'a>(sums: &'a str, name: &str) -> Option<&'a str> {
    sums.lines().find_map(|l| {
        let (sum, file) = l.split_once(char::is_whitespace)?;
        (file.trim_start().trim_start_matches('*') == name).then_some(sum)
    })
}

/// The new .deb or .rpm, installed by the system's tool (with sudo).
fn package(version: &str, name: &str, tool: &[&str]) -> Result<(), String> {
    let (_dir, file) = download(version, name)?;
    eprintln!("Installing it: sudo {} {}", tool.join(" "), file.display());
    run_cmd(Command::new("sudo").args(tool).arg(&file))
}

/// The new AppImage in place of `file`, through a temporary name next to
/// it, so a failed download leaves the old one.
fn appimage(version: &str, file: &Path) -> Result<(), String> {
    if env::consts::ARCH != "x86_64" {
        return Err("The AppImage is only built for x86_64".into());
    }
    let (_dir, new) = download(version, &format!("tuinamp-{version}-x86_64.AppImage"))?;
    let next = file.with_extension("new");
    std::fs::copy(&new, &next).map_err(|e| format!("{}: {e}", next.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&next, std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
    }
    std::fs::rename(&next, file).map_err(|e| format!("{}: {e}", file.display()))?;
    eprintln!("Updated {}", file.display());
    Ok(())
}

fn run_cmd(cmd: &mut Command) -> Result<(), String> {
    let name = cmd.get_program().to_string_lossy().into_owned();
    match cmd.status() {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => Err(format!("{name} failed ({s})")),
        Err(e) => Err(format!("couldn't run {name}: {e}")),
    }
}

/// A folder under the system's temporary one, deleted when dropped.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Result<Self, String> {
        let dir = env::temp_dir().join(format!("tuinamp-update-{}", std::process::id()));
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        Ok(Self(dir))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn detect(exe: &str, appimage: Option<&str>, windows: bool, owner: Option<&'static str>) -> Method {
        of(
            Some(Path::new(exe)),
            appimage.map(PathBuf::from),
            Some(Path::new("/home/me/.cargo/bin")),
            windows,
            |tool: &str, _: &[&str]| Some(tool) == owner,
        )
    }

    #[test]
    fn how_it_was_installed() {
        assert_eq!(detect("/home/me/.local/bin/tuinamp", None, false, None), Method::Script("/home/me/.local".into()));
        assert_eq!(
            detect("/data/data/com.termux/files/usr/bin/tuinamp", None, false, None),
            Method::Script("/data/data/com.termux/files/usr".into())
        );
        assert_eq!(detect("/usr/local/bin/tuinamp", None, false, None), Method::Script("/usr/local".into()));
        assert_eq!(detect("/home/me/.cargo/bin/tuinamp", None, false, None), Method::Cargo);
        assert_eq!(detect("/usr/bin/tuinamp", None, false, Some("dpkg")), Method::Deb);
        assert_eq!(detect("/usr/bin/tuinamp", None, false, Some("rpm")), Method::Rpm);
        assert_eq!(detect("/usr/bin/tuinamp", None, false, None), Method::Other);
        assert_eq!(
            detect("/tmp/.mount_x/usr/bin/tuinamp", Some("/home/me/Apps/t.AppImage"), false, None),
            Method::AppImage("/home/me/Apps/t.AppImage".into())
        );
        assert_eq!(detect("/home/me/src/tuinamp/target/release/tuinamp", None, false, None), Method::Other);
        assert_eq!(
            detect(r"C:\Users\me\AppData\Local\Microsoft\WinGet\Packages\giquo.Tuinamp\tuinamp.exe", None, true, None),
            Method::Winget
        );
        assert_eq!(detect(r"C:\Users\me\Downloads\Tuinamp-1.2.0\tuinamp.exe", None, true, None), Method::Other);
    }

    #[test]
    fn package_names_and_sums() {
        assert_eq!(rpm_name("1.2.0").is_ok(), matches!(env::consts::ARCH, "x86_64" | "aarch64"));
        let sums = "abc  tuinamp_1.2.0-1_amd64.deb\ndef *tuinamp-1.2.0-x86_64.AppImage\n";
        assert_eq!(expected_sum(sums, "tuinamp_1.2.0-1_amd64.deb"), Some("abc"));
        assert_eq!(expected_sum(sums, "tuinamp-1.2.0-x86_64.AppImage"), Some("def"));
        assert_eq!(expected_sum(sums, "tuinamp.deb"), None);
    }
}
