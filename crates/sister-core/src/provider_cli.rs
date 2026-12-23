//! 已安裝 CLI 大腦的共同接線表。
//!
//! desktop 用這張表做偵測／登入，`sister` 的 hidden bridge 用同一張表做
//! 非互動呼叫。兩邊不能各自手抄參數：登入測通一套、recorder 實際跑另一套，
//! 畫面就會把一個不能用的選擇寫成「使用中」。

use fs4::FileExt;
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const BRIDGE_COMMAND: &str = "brain-cli-bridge";
pub const READY_TOKEN: &str = "AI_SISTER_READY_7219";
pub const READY_PROMPT: &str =
    "This is a connection test. Reply with exactly AI_SISTER_READY_7219 and nothing else.";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BrainProvider {
    Claude,
    Codex,
    Gemini,
    Grok,
}

impl BrainProvider {
    pub const ALL: [Self; 4] = [Self::Claude, Self::Codex, Self::Gemini, Self::Grok];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Gemini => "gemini",
            Self::Grok => "grok",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code",
            Self::Codex => "Codex CLI",
            Self::Gemini => "Gemini CLI",
            Self::Grok => "Grok CLI",
        }
    }

    pub const fn command_name(self) -> &'static str {
        self.id()
    }

    pub const fn login_args(self) -> &'static [&'static str] {
        match self {
            Self::Claude => &["auth", "login"],
            Self::Codex => &["login", "--device-auth"],
            Self::Gemini => &[],
            Self::Grok => &["login", "--device-auth"],
        }
    }

    pub const fn version_args(self) -> &'static [&'static str] {
        &["--version"]
    }

    /// prompt 仍從 bridge 的 stdin 進來；這裡只列不含正文的固定參數。
    pub fn runtime_args(self, grok_prompt: Option<&Path>) -> Vec<String> {
        match self {
            Self::Claude => [
                "-p",
                "--tools",
                "",
                "--disable-slash-commands",
                "--no-session-persistence",
                "--safe-mode",
                "--strict-mcp-config",
                "--permission-prompts",
                "none",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect(),
            Self::Codex => [
                "exec",
                "--skip-git-repo-check",
                "--ephemeral",
                "--color",
                "never",
                "--sandbox",
                "read-only",
                "--ignore-rules",
                "-",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect(),
            Self::Gemini => ["--output-format", "text", "--approval-mode", "plan"]
                .into_iter()
                .map(str::to_owned)
                .collect(),
            Self::Grok => {
                let prompt = grok_prompt.expect("Grok runtime 必須先建立 prompt file");
                vec![
                    "--prompt-file".to_owned(),
                    prompt.to_string_lossy().into_owned(),
                    "--output-format".to_owned(),
                    "plain".to_owned(),
                    "--disable-web-search".to_owned(),
                    "--no-subagents".to_owned(),
                    "--permission-mode".to_owned(),
                    "plan".to_owned(),
                    "--sandbox".to_owned(),
                    "read-only".to_owned(),
                    "--max-turns".to_owned(),
                    "1".to_owned(),
                    "--verbatim".to_owned(),
                ]
            }
        }
    }

    pub fn from_id(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|provider| provider.id() == value)
    }
}

impl fmt::Display for BrainProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.id())
    }
}

/// 寫進 `[brain]` 的完整 argv。正文不在裡面，只會由 recorder 寫到 bridge stdin。
pub fn bridge_args(provider: BrainProvider, executable: &Path) -> Vec<String> {
    vec![
        BRIDGE_COMMAND.to_owned(),
        provider.id().to_owned(),
        executable.to_string_lossy().into_owned(),
    ]
}

/// 只接受這一版自己寫出的 exact shape，不用「args 裡剛好有 grok」猜。
pub fn parse_bridge_args(args: &[String]) -> Option<(BrainProvider, PathBuf)> {
    let [bridge, provider, executable] = args else {
        return None;
    };
    if bridge != BRIDGE_COMMAND || executable.trim().is_empty() {
        return None;
    }
    Some((BrainProvider::from_id(provider)?, PathBuf::from(executable)))
}

pub fn output_has_ready_token(stdout: &str) -> bool {
    stdout.lines().any(|line| line.trim() == READY_TOKEN)
}

const WORKSPACES: &str = "provider-workspaces-v1";

/// 暫存目錄底下屬於這個帳號的那一層。Unix 的 `/tmp` 是所有帳號共用的，所以名字
/// 帶著 uid：別的帳號先建了自己的那一層，不會讓這個帳號開不了工作目錄。
fn app_directory() -> String {
    #[cfg(unix)]
    {
        // SAFETY: geteuid 沒有前置條件，也不會失敗。
        format!("AI-Sister-{}", unsafe { libc::geteuid() })
    }
    #[cfg(not(unix))]
    {
        "AI-Sister".to_owned()
    }
}
pub const BRIDGE_ROOT: &str = "AI_SISTER_BRIDGE_ROOT";
static CLEANUP_LOG: std::sync::OnceLock<fn(&str)> = std::sync::OnceLock::new();

/// 沒有主控台的桌面程式把清理失敗寫到既有記錄檔。訊息不帶路徑或正文。
pub fn set_workspace_cleanup_log(log: fn(&str)) {
    let _ = CLEANUP_LOG.set(log);
}

/// 鎖放在目錄外，遞迴刪除只做了一半時也能在下一次啟動認出它。
pub struct PrivateWorkspace {
    path: PathBuf,
    _owner: File,
    marker: Option<PathBuf>,
}

impl PrivateWorkspace {
    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn create() -> io::Result<Self> {
        let mut directory = std::path::absolute(std::env::temp_dir())?;
        for name in [app_directory().as_str(), WORKSPACES] {
            directory.push(name);
            if let Err(error) = create_private_directory(&directory)
                && error.kind() != io::ErrorKind::AlreadyExists
            {
                return Err(error);
            }
            check_directory(&directory, true)?;
        }
        Self::create_in(&directory)
    }

    fn create_in(directory: &Path) -> io::Result<Self> {
        for entry in fs::read_dir(directory)? {
            let path = entry?.path();
            if workspace_name(&path).is_some()
                && let Err(error) = sweep_one(&path)
                && error.kind() != io::ErrorKind::NotFound
            {
                report_cleanup_error(error);
            }
        }

        let path = new_path(directory)?;
        let marker = path.with_extension("lock");
        // 先鎖再建目錄。掃描只看目錄，任何看得見的新目錄都已有 owner。
        let mut owner = owner_options().create_new(true).open(&marker)?;
        owner.write_all(owner_tag(&path).as_bytes())?;
        FileExt::try_lock_shared(&owner)?;
        create_private_directory(&path)?;
        Ok(Self {
            path,
            _owner: owner,
            marker: Some(marker),
        })
    }

    /// bridge 直接用外層交來的根。Windows 系統帳號的暫存路徑不一定採用 TMP。
    pub fn for_bridge() -> io::Result<Self> {
        let Some(root) = std::env::var_os(BRIDGE_ROOT) else {
            return Self::create();
        };
        let root = PathBuf::from(root);
        let parent = root.parent().ok_or(io::ErrorKind::InvalidInput)?;
        let app = parent.parent().ok_or(io::ErrorKind::InvalidInput)?;
        if !root.is_absolute()
            || app.file_name() != Some(app_directory().as_ref())
            || parent.file_name() != Some(WORKSPACES.as_ref())
            || workspace_name(&root).is_none()
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        check_directory(app, true)?;
        check_directory(parent, true)?;
        check_directory(&root, true)?;
        // 外層若意外退出，仍在跑的 bridge 也能擋住其他行程的清掃。
        let owner = open_owner(&root)?;
        FileExt::try_lock_shared(&owner)?;
        verify_owner(&owner, &root)?;
        let path = new_path(&root)?;
        create_private_directory(&path)?;
        Ok(Self {
            path,
            _owner: owner,
            marker: None,
        })
    }

    /// bridge 被強制終止時跑不到 Drop，外層等整個行程樹收尾後再清一次。
    pub fn supervise_bridge(command: &mut std::process::Command) -> io::Result<Option<Self>> {
        let mut args = command.get_args();
        if args.len() != 3
            || args.next() != Some(std::ffi::OsStr::new(BRIDGE_COMMAND))
            || args
                .next()
                .and_then(|arg| arg.to_str())
                .and_then(BrainProvider::from_id)
                .is_none()
        {
            return Ok(None);
        }
        let root = Self::create()?;
        command.env(BRIDGE_ROOT, root.path());
        command.env(if cfg!(windows) { "TMP" } else { "TMPDIR" }, root.path());
        Ok(Some(root))
    }
}

impl Drop for PrivateWorkspace {
    fn drop(&mut self) {
        let remove = || cleanup(&self.path, self.marker.as_deref());
        // 被 Job Object 終止的行程還要一點時間才放掉這個目錄。事後清掃別人留下的
        // 目錄不走這條：那裡刪不掉就等下一次呼叫。
        #[cfg(windows)]
        let removed = crate::retry::briefly(
            crate::retry::Budget::REMOVE_WORKSPACE,
            crate::retry::held_by_another_process,
            remove,
        );
        #[cfg(not(windows))]
        let removed = remove();
        if let Err(error) = removed {
            report_cleanup_error(error);
        }
    }
}

fn report_cleanup_error(error: io::Error) {
    let message = format!("CLI 工作目錄沒有刪乾淨：{error}");
    if let Some(log) = CLEANUP_LOG.get() {
        log(&message);
    } else {
        let _ = writeln!(io::stderr(), "{message}");
    }
}

fn new_path(directory: &Path) -> io::Result<PathBuf> {
    let mut bytes = [0; 16];
    getrandom::getrandom(&mut bytes).map_err(|error| io::Error::other(error.to_string()))?;
    Ok(directory.join(format!("run-{:032x}", u128::from_le_bytes(bytes))))
}

fn workspace_name(path: &Path) -> Option<&str> {
    let name = path.file_name()?.to_str()?;
    let id = name.strip_prefix("run-")?;
    (id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit())).then_some(name)
}

fn owner_tag(path: &Path) -> String {
    format!("AI-Sister/{WORKSPACES}/{}", workspace_name(path).unwrap())
}

fn owner_options() -> OpenOptions {
    let mut options = OpenOptions::new();
    options.read(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0);
    }
    options
}

fn open_owner(path: &Path) -> io::Result<File> {
    let file = owner_options().open(path.with_extension("lock"))?;
    if !sister_hands::master_stop::opened_handle_is_regular(&file.metadata()?) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(file)
}

fn verify_owner(mut owner: &File, path: &Path) -> io::Result<()> {
    let tag = owner_tag(path);
    let mut bytes = vec![0; tag.len()];
    if owner.metadata()?.len() != tag.len() as u64
        || owner.read_exact(&mut bytes).is_err()
        || bytes != tag.as_bytes()
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(())
}

fn sweep_one(path: &Path) -> io::Result<()> {
    check_directory(path, false)?;
    let owner = open_owner(path)?;
    match FileExt::try_lock(&owner) {
        Ok(()) => {
            verify_owner(&owner, path)?;
            cleanup(path, Some(&path.with_extension("lock")))
        }
        Err(fs4::TryLockError::WouldBlock) => Ok(()),
        Err(fs4::TryLockError::Error(error)) => Err(error),
    }
}

fn check_directory(path: &Path, private: bool) -> io::Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_dir() || is_link(&metadata) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if metadata.uid() != unsafe { libc::geteuid() } || (private && metadata.mode() & 0o077 != 0)
        {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
    }
    #[cfg(not(unix))]
    let _ = private;
    Ok(())
}

fn is_link(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
            return true;
        }
    }
    metadata.is_symlink()
}

fn cleanup(path: &Path, marker: Option<&Path>) -> io::Result<()> {
    if fs::remove_dir_all(path).is_err()
        && !matches!(fs::symlink_metadata(path), Err(error) if error.kind() == io::ErrorKind::NotFound)
    {
        // 即使只有部分目錄能恢復，也再刪一次。仍有殘留就保留外側的鎖檔。
        let repaired = restore_permissions(path);
        if let Err(error) = fs::remove_dir_all(path) {
            repaired?;
            return Err(error);
        }
    }
    if let Some(marker) = marker {
        fs::remove_file(marker)?;
    }
    Ok(())
}

#[cfg(unix)]
fn restore_permissions(path: &Path) -> io::Result<()> {
    use std::ffi::{CStr, CString};
    use std::os::unix::ffi::OsStrExt;

    fn repair(parent: libc::c_int, name: &CStr) -> io::Result<()> {
        // 只替目錄補權限。每一層都從已開啟的父目錄找下一層，不沿連結改到外面。
        let flags = libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC;
        let open = || unsafe { libc::openat(parent, name.as_ptr(), flags) };
        let mut fd = open();
        if fd < 0 {
            let error = io::Error::last_os_error();
            match error.raw_os_error() {
                Some(libc::ENOTDIR | libc::ELOOP | libc::ENOENT) => return Ok(()),
                Some(libc::EACCES) => {
                    // 0000 的目錄連讀都打不開，先以父目錄為準恢復擁有者權限。
                    if unsafe {
                        libc::fchmodat(parent, name.as_ptr(), 0o700, libc::AT_SYMLINK_NOFOLLOW)
                    } != 0
                    {
                        return Err(io::Error::last_os_error());
                    }
                    fd = open();
                }
                _ => return Err(error),
            }
        }
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // fdopendir 成功後由 closedir 一起收回 fd。
        unsafe {
            let dir = libc::fdopendir(fd);
            if dir.is_null() {
                let error = io::Error::last_os_error();
                libc::close(fd);
                return Err(error);
            }
            let result = (|| {
                if libc::fchmod(fd, 0o700) != 0 {
                    return Err(io::Error::last_os_error());
                }
                loop {
                    let entry = libc::readdir(dir);
                    if entry.is_null() {
                        return Ok(());
                    }
                    let child = CStr::from_ptr((*entry).d_name.as_ptr());
                    if !matches!(child.to_bytes(), b"." | b"..") {
                        repair(fd, child)?;
                    }
                }
            })();
            libc::closedir(dir);
            result
        }
    }
    repair(libc::AT_FDCWD, &CString::new(path.as_os_str().as_bytes())?)
}

/// Windows 的 `remove_dir_all` 會連唯讀屬性一起處理；刪不掉通常是檔案還被別的
/// 行程開著，那不是改權限救得回來的，留給下一次清掃。
#[cfg(not(unix))]
fn restore_permissions(_: &Path) -> io::Result<()> {
    Ok(())
}

fn create_private_directory(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        let mut builder = std::fs::DirBuilder::new();
        builder.mode(0o700);
        builder.create(path)
    }
    #[cfg(not(unix))]
    {
        std::fs::DirBuilder::new().create(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn sweep_keeps_live_owner_and_removes_workspace_after_owner_exit() {
        use std::io::{BufRead, BufReader, Read, Write};
        use std::process::{Command, Stdio};

        const PARENT: &str = "SISTER_TEST_WORKSPACE_PARENT";
        if let Some(parent) = std::env::var_os(PARENT) {
            let root = PrivateWorkspace::create_in(Path::new(&parent)).unwrap();
            fs::write(root.path().join("prompt"), "private").unwrap();
            println!("\n{}", root.path().file_name().unwrap().to_str().unwrap());
            std::io::stdout().flush().unwrap();
            std::io::stdin().read_exact(&mut [0]).unwrap();
            // 模擬行程中途結束，刻意略過 Drop。
            std::process::exit(0);
        }

        let fixture = PrivateWorkspace::create().unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "provider_cli::tests::sweep_keeps_live_owner_and_removes_workspace_after_owner_exit", "--nocapture"])
            .env(PARENT, fixture.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let name = BufReader::new(child.stdout.take().unwrap())
            .lines()
            .map(Result::unwrap)
            .find(|line| line.starts_with("run-"))
            .unwrap();
        let path = fixture.path().join(name);
        let unrelated = fixture.path().join("run-00000000000000000000000000000000");
        fs::create_dir(&unrelated).unwrap();
        fs::write(unrelated.join("keep"), "unrelated").unwrap();
        let live = PrivateWorkspace::create_in(fixture.path()).unwrap();
        assert_eq!(fs::read_to_string(path.join("prompt")).unwrap(), "private");
        child.stdin.take().unwrap().write_all(b"x").unwrap();
        assert!(child.wait().unwrap().success());
        assert!(path.join("prompt").exists());
        let _next = PrivateWorkspace::create_in(fixture.path()).unwrap();
        assert!(!path.exists());
        assert!(live.path().is_dir());
        assert_eq!(
            fs::read_to_string(unrelated.join("keep")).unwrap(),
            "unrelated"
        );
    }

    #[cfg(unix)]
    #[test]
    fn failed_cleanup_is_reported_and_retried_on_next_sweep() {
        use std::os::unix::fs::PermissionsExt;
        use std::process::Command;

        const PARENT: &str = "SISTER_TEST_UNWRITABLE_PARENT";
        if let Some(parent) = std::env::var_os(PARENT) {
            let parent = Path::new(&parent);
            let root = PrivateWorkspace::create_in(parent).unwrap();
            fs::write(root.path().join("prompt"), "private").unwrap();
            fs::set_permissions(parent, fs::Permissions::from_mode(0o500)).unwrap();
            drop(root);
            return;
        }
        // root 可略過檔案權限，無法用唯讀父目錄製造刪除失敗。
        if unsafe { libc::geteuid() } == 0 {
            return;
        }
        let fixture = PrivateWorkspace::create().unwrap();
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "provider_cli::tests::failed_cleanup_is_reported_and_retried_on_next_sweep",
                "--nocapture",
            ])
            .env(PARENT, fixture.path())
            .output()
            .unwrap();
        fs::set_permissions(fixture.path(), fs::Permissions::from_mode(0o700)).unwrap();
        assert!(output.status.success());
        assert!(String::from_utf8_lossy(&output.stderr).contains("CLI 工作目錄沒有刪乾淨"));
        assert!(fs::read_dir(fixture.path()).unwrap().next().is_some());
        drop(PrivateWorkspace::create_in(fixture.path()).unwrap());
        assert!(fs::read_dir(fixture.path()).unwrap().next().is_none());
    }

    #[cfg(unix)]
    #[test]
    fn sweep_rejects_linked_roots_linked_locks_and_mismatched_markers() {
        use std::os::unix::fs::symlink;

        let fixture = PrivateWorkspace::create().unwrap();
        let outside = PrivateWorkspace::create().unwrap();
        let linked = new_path(fixture.path()).unwrap();
        symlink(outside.path(), &linked).unwrap();
        fs::write(linked.with_extension("lock"), owner_tag(&linked)).unwrap();
        let fake = new_path(fixture.path()).unwrap();
        fs::create_dir(&fake).unwrap();
        let target = outside.path().join("target");
        fs::write(&target, owner_tag(&fake)).unwrap();
        symlink(&target, fake.with_extension("lock")).unwrap();
        let mismatch = new_path(fixture.path()).unwrap();
        fs::create_dir(&mismatch).unwrap();
        fs::write(mismatch.with_extension("lock"), owner_tag(&fake)).unwrap();
        drop(PrivateWorkspace::create_in(fixture.path()).unwrap());
        assert!(linked.is_symlink());
        assert!(fake.is_dir());
        assert!(fake.with_extension("lock").is_symlink());
        assert!(mismatch.is_dir());
        assert_eq!(fs::read_to_string(target).unwrap(), owner_tag(&fake));
    }

    #[test]
    fn four_provider_ids_and_login_routes_are_exact() {
        assert_eq!(
            BrainProvider::ALL.map(BrainProvider::id),
            ["claude", "codex", "gemini", "grok"]
        );
        assert_eq!(BrainProvider::Claude.login_args(), ["auth", "login"]);
        assert_eq!(
            BrainProvider::Codex.login_args(),
            ["login", "--device-auth"]
        );
        assert!(BrainProvider::Gemini.login_args().is_empty());
        assert_eq!(BrainProvider::Grok.login_args(), ["login", "--device-auth"]);
    }

    #[test]
    fn bridge_round_trip_never_puts_prompt_in_argv() {
        for provider in BrainProvider::ALL {
            let executable = Path::new("C:\\Tools\\provider.exe");
            let args = bridge_args(provider, executable);
            assert!(!args.iter().any(|arg| arg.contains(READY_PROMPT)));
            assert_eq!(
                parse_bridge_args(&args),
                Some((provider, executable.to_path_buf()))
            );
        }
    }

    #[test]
    fn malformed_bridge_shapes_are_not_recognized() {
        assert!(parse_bridge_args(&[]).is_none());
        assert!(parse_bridge_args(&[BRIDGE_COMMAND.into(), "claude".into(), "".into()]).is_none());
        assert!(
            parse_bridge_args(&[
                BRIDGE_COMMAND.into(),
                "claude".into(),
                "provider.exe".into(),
                "extra".into(),
            ])
            .is_none()
        );
    }

    #[test]
    fn readiness_requires_an_exact_output_line() {
        assert!(output_has_ready_token(READY_TOKEN));
        assert!(output_has_ready_token(&format!("noise\n{READY_TOKEN}\n")));
        assert!(!output_has_ready_token("AI_SISTER_READY"));
        assert!(!output_has_ready_token(&format!("prefix {READY_TOKEN}")));
    }

    #[test]
    fn runtime_profiles_are_noninteractive_and_prompt_free() {
        for provider in BrainProvider::ALL {
            let prompt_file = Path::new("C:\\Temp\\prompt.txt");
            let args = provider.runtime_args(Some(prompt_file));
            assert!(!args.iter().any(|arg| arg.contains(READY_PROMPT)));
            match provider {
                BrainProvider::Claude => assert!(args.iter().any(|arg| arg == "-p")),
                BrainProvider::Codex => assert_eq!(args.last().map(String::as_str), Some("-")),
                BrainProvider::Gemini => {
                    assert!(args.windows(2).any(|w| w == ["--approval-mode", "plan"]))
                }
                BrainProvider::Grok => assert!(
                    args.windows(2)
                        .any(|w| w == ["--prompt-file", prompt_file.to_str().unwrap()])
                ),
            }
        }
    }
}
