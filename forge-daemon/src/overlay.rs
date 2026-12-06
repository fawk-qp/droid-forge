use anyhow::{anyhow, Result};
use serde::Serialize;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;
use tokio::sync::RwLock;

#[cfg(unix)]
use nix::mount::{mount, umount2, MntFlags, MsFlags};

pub trait MountBackend: Send + Sync {
    fn mount_overlay(
        &self,
        lowerdir: &Path,
        upperdir: &Path,
        workdir: &Path,
        merged: &Path,
    ) -> Result<()>;
    fn bind_mount(&self, source: &Path, target: &Path) -> Result<()>;
    fn unmount_lazy(&self, target: &Path) -> Result<()>;
}

#[cfg(unix)]
#[derive(Debug, Default, Clone, Copy)]
pub struct NixMountBackend;

#[cfg(unix)]
impl MountBackend for NixMountBackend {
    fn mount_overlay(
        &self,
        lowerdir: &Path,
        upperdir: &Path,
        workdir: &Path,
        merged: &Path,
    ) -> Result<()> {
        let data = format!(
            "lowerdir={},upperdir={},workdir={}",
            lowerdir.display(),
            upperdir.display(),
            workdir.display()
        );
        mount(
            None::<&Path>,
            merged,
            Some(Path::new("overlay")),
            MsFlags::empty(),
            Some(Path::new(&data)),
        )
        .map_err(|e| anyhow!("overlay mount failed: {e}"))
    }

    fn bind_mount(&self, source: &Path, target: &Path) -> Result<()> {
        mount(
            Some(source),
            target,
            None::<&Path>,
            MsFlags::MS_BIND | MsFlags::MS_REC,
            None::<&Path>,
        )
        .map_err(|e| {
            anyhow!(
                "bind mount {} -> {} failed: {e}",
                source.display(),
                target.display()
            )
        })
    }

    fn unmount_lazy(&self, target: &Path) -> Result<()> {
        umount2(target, MntFlags::MNT_DETACH)
            .map_err(|e| anyhow!("lazy unmount {} failed: {e}", target.display()))
    }
}

#[cfg(not(unix))]
#[derive(Debug, Default, Clone, Copy)]
pub struct UnsupportedMountBackend;

#[cfg(not(unix))]
impl MountBackend for UnsupportedMountBackend {
    fn mount_overlay(
        &self,
        _lowerdir: &Path,
        _upperdir: &Path,
        _workdir: &Path,
        _merged: &Path,
    ) -> Result<()> {
        Err(anyhow!("overlay mounts are only supported on unix"))
    }

    fn bind_mount(&self, _source: &Path, _target: &Path) -> Result<()> {
        Err(anyhow!("bind mounts are only supported on unix"))
    }

    fn unmount_lazy(&self, _target: &Path) -> Result<()> {
        Err(anyhow!("unmount is only supported on unix"))
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct SandboxHandle {
    pub thread_id: String,
    pub merged_dir: PathBuf,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExecResult {
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
}

pub fn sanitize_thread_id(thread_id: &str) -> Result<String> {
    let valid = !thread_id.is_empty()
        && thread_id.len() <= 64
        && thread_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    if valid {
        Ok(thread_id.to_string())
    } else {
        Err(anyhow!(
            "invalid thread_id: must be 1-64 chars of [A-Za-z0-9_-]"
        ))
    }
}

pub fn create_env(
    thread_id: &str,
    base_rootfs: &Path,
    sandbox_root: &Path,
    backend: &dyn MountBackend,
) -> Result<SandboxHandle> {
    let thread_id = sanitize_thread_id(thread_id)?;
    let thread_dir = sandbox_root.join(&thread_id);
    let upper = thread_dir.join("upper");
    let work = thread_dir.join("work");
    let merged = thread_dir.join("merged");

    for dir in [
        thread_dir.clone(),
        upper.clone(),
        work.clone(),
        merged.clone(),
        upper.join("dev"),
        upper.join("proc"),
        upper.join("sys"),
    ] {
        std::fs::create_dir_all(&dir)
            .map_err(|e| anyhow!("failed to create {}: {e}", dir.display()))?;
    }

    if let Err(e) = backend.mount_overlay(base_rootfs, &upper, &work, &merged) {
        let _ = std::fs::remove_dir_all(&thread_dir);
        return Err(e);
    }

    // Empty dirs in upper surface in merged so the bind targets exist even if
    // the base rootfs lacks them.
    for name in ["dev", "proc", "sys"] {
        let source = PathBuf::from(format!("/{name}"));
        if let Err(e) = backend.bind_mount(&source, &merged.join(name)) {
            let _ = backend.unmount_lazy(&merged);
            let _ = std::fs::remove_dir_all(&thread_dir);
            return Err(e);
        }
    }

    Ok(SandboxHandle {
        thread_id,
        merged_dir: merged,
    })
}

pub fn destroy_env(handle: &SandboxHandle, backend: &dyn MountBackend) -> Result<()> {
    tracing::info!(
        thread_id = %handle.thread_id,
        merged_dir = %handle.merged_dir.display(),
        "destroying sandbox"
    );
    let merged = &handle.merged_dir;
    for name in ["dev", "sys", "proc"] {
        let _ = backend.unmount_lazy(&merged.join(name));
    }
    backend
        .unmount_lazy(merged)
        .map_err(|e| anyhow!("failed to unmount {}: {e}", merged.display()))?;
    if let Some(thread_dir) = merged.parent() {
        let _ = std::fs::remove_dir_all(thread_dir);
    }
    Ok(())
}

pub async fn exec_in_sandbox(
    handle: &SandboxHandle,
    command: &str,
    timeout_ms: u64,
    active_pids: &RwLock<HashSet<i32>>,
) -> Result<ExecResult> {
    tracing::info!(
        thread_id = %handle.thread_id,
        merged_dir = %handle.merged_dir.display(),
        %command,
        "executing in sandbox"
    );
    let child = Command::new("chroot")
        .arg(&handle.merged_dir)
        .arg("/bin/bash")
        .arg("-c")
        .arg(command)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| anyhow!("failed to spawn sandbox command: {e}"))?;

    let pid = child.id().map(|id| id as i32);
    if let Some(pid) = pid {
        active_pids.write().await.insert(pid);
    }

    let waited =
        tokio::time::timeout(Duration::from_millis(timeout_ms), child.wait_with_output()).await;

    if let Some(pid) = pid {
        active_pids.write().await.remove(&pid);
    }

    match waited {
        Ok(Ok(output)) => Ok(ExecResult {
            exit_code: output.status.code(),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            timed_out: false,
        }),
        Ok(Err(e)) => Err(anyhow!("failed to wait for sandbox command: {e}")),
        Err(_) => Ok(ExecResult {
            exit_code: None,
            stdout: String::new(),
            stderr: String::new(),
            timed_out: true,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[derive(Default)]
    struct MockMountBackend {
        mounts: Mutex<Vec<String>>,
        binds: Mutex<Vec<(PathBuf, PathBuf)>>,
        unmounts: Mutex<Vec<PathBuf>>,
    }

    impl MockMountBackend {
        fn mounts(&self) -> Vec<String> {
            self.mounts.lock().map(|g| g.clone()).unwrap_or_default()
        }

        fn binds(&self) -> Vec<(PathBuf, PathBuf)> {
            self.binds.lock().map(|g| g.clone()).unwrap_or_default()
        }

        fn unmounts(&self) -> Vec<PathBuf> {
            self.unmounts.lock().map(|g| g.clone()).unwrap_or_default()
        }
    }

    impl MountBackend for MockMountBackend {
        fn mount_overlay(
            &self,
            lowerdir: &Path,
            upperdir: &Path,
            workdir: &Path,
            merged: &Path,
        ) -> Result<()> {
            let entry = format!(
                "lowerdir={},upperdir={},workdir={} -> {}",
                lowerdir.display(),
                upperdir.display(),
                workdir.display(),
                merged.display()
            );
            if let Ok(mut g) = self.mounts.lock() {
                g.push(entry);
            }
            Ok(())
        }

        fn bind_mount(&self, source: &Path, target: &Path) -> Result<()> {
            if let Ok(mut g) = self.binds.lock() {
                g.push((source.to_path_buf(), target.to_path_buf()));
            }
            Ok(())
        }

        fn unmount_lazy(&self, target: &Path) -> Result<()> {
            if let Ok(mut g) = self.unmounts.lock() {
                g.push(target.to_path_buf());
            }
            Ok(())
        }
    }

    #[test]
    fn sanitize_thread_id_accepts_valid() -> anyhow::Result<()> {
        for id in ["a", "thread-1", "Agent_42"] {
            assert_eq!(sanitize_thread_id(id).ok().as_deref(), Some(id));
        }
        let longest = "x".repeat(64);
        assert_eq!(
            sanitize_thread_id(&longest).ok().as_deref(),
            Some(longest.as_str())
        );
        Ok(())
    }

    #[test]
    fn sanitize_thread_id_rejects_invalid() -> anyhow::Result<()> {
        for id in [
            "",
            "../escape",
            "a/b",
            "a b",
            "a.b",
            "thread;rm",
            "caf\u{e9}",
        ] {
            assert!(
                sanitize_thread_id(id).is_err(),
                "expected rejection: {id:?}"
            );
        }
        assert!(sanitize_thread_id(&"x".repeat(65)).is_err());
        Ok(())
    }

    #[test]
    fn create_and_destroy_env_lifecycle() -> anyhow::Result<()> {
        let base = tempfile::tempdir()?;
        let root = tempfile::tempdir()?;
        let backend = MockMountBackend::default();

        let handle = create_env("t1", base.path(), root.path(), &backend)?;
        assert_eq!(handle.thread_id, "t1");
        assert!(handle.merged_dir.is_dir());
        assert!(root.path().join("t1").join("upper").is_dir());
        assert_eq!(backend.mounts().len(), 1);
        assert_eq!(backend.binds().len(), 3);

        destroy_env(&handle, &backend)?;
        assert!(!handle.merged_dir.exists());
        assert!(!root.path().join("t1").exists());

        let unmounts = backend.unmounts();
        assert_eq!(unmounts.len(), 4);
        assert_eq!(unmounts.last(), Some(&handle.merged_dir));
        Ok(())
    }

    #[test]
    fn create_env_rejects_bad_thread_id() -> anyhow::Result<()> {
        let base = tempfile::tempdir()?;
        let root = tempfile::tempdir()?;
        let backend = MockMountBackend::default();
        assert!(create_env("../x", base.path(), root.path(), &backend).is_err());
        assert!(backend.mounts().is_empty());
        Ok(())
    }
}
