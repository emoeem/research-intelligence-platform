use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use sha2::{Digest, Sha256};

const SEMGREP_ENV_ROOT: &str = "/home/emo/.local/share/uv/tools/semgrep";
const PYTHON_RUNTIME_ROOT: &str =
    "/home/emo/.local/share/uv/python/cpython-3.14.0-linux-x86_64-gnu";
const SEMGREP_BINARY: &str = "/home/emo/.local/share/uv/tools/semgrep/bin/semgrep";
const EXPECTED_ENVIRONMENT_SHA256: &str =
    "96e786424ffcb94eb63b0cd284475e728b5a54afa8bf6f28d68715b6e5a5b280";
const EXPECTED_RULES_SHA256: &str =
    "021ddfec2c69b0b78be51b8800d3e85645adf4a473f6c0688d28fca67532bf29";
const MAX_INPUT_BYTES: u64 = 5_000_000;

fn update_field(hasher: &mut Sha256, tag: u8, value: &[u8]) {
    hasher.update([tag]);
    hasher.update((value.len() as u64).to_be_bytes());
    hasher.update(value);
}

fn hex_digest(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn hash_file(path: &Path) -> io::Result<[u8; 32]> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hasher.finalize().into())
}

#[cfg(unix)]
fn path_bytes(path: &OsStr) -> &[u8] {
    use std::os::unix::ffi::OsStrExt;
    path.as_bytes()
}

#[cfg(not(unix))]
fn path_bytes(path: &OsStr) -> &[u8] {
    path.to_str().unwrap_or_default().as_bytes()
}

fn hash_tree_entry(root: &Path, path: &Path, hasher: &mut Sha256) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    let relative = path.strip_prefix(root).map_err(io::Error::other)?;
    let name = path.file_name().unwrap_or_default();
    if name == "__pycache__"
        || matches!(
            path.extension().and_then(OsStr::to_str),
            Some("pyc" | "pyo")
        )
    {
        return Ok(());
    }

    let metadata = fs::symlink_metadata(path)?;
    let mode = metadata.permissions().mode() & 0o7777;
    if metadata.file_type().is_symlink() {
        update_field(hasher, b'L', path_bytes(relative.as_os_str()));
        update_field(hasher, b'M', &mode.to_be_bytes());
        let target = fs::read_link(path)?;
        update_field(hasher, b'T', path_bytes(target.as_os_str()));
    } else if metadata.is_dir() {
        update_field(hasher, b'D', path_bytes(relative.as_os_str()));
        update_field(hasher, b'M', &mode.to_be_bytes());
        let mut entries = fs::read_dir(path)?.collect::<Result<Vec<_>, _>>()?;
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            hash_tree_entry(root, &entry.path(), hasher)?;
        }
    } else if metadata.is_file() {
        update_field(hasher, b'F', path_bytes(relative.as_os_str()));
        update_field(hasher, b'M', &mode.to_be_bytes());
        update_field(hasher, b'S', &metadata.len().to_be_bytes());
        update_field(hasher, b'H', &hash_file(path)?);
    } else {
        return Err(io::Error::other(format!(
            "unsupported file type in pinned environment: {}",
            path.display()
        )));
    }
    Ok(())
}

fn fingerprint_roots(roots: &[(&str, &Path)]) -> io::Result<String> {
    let mut hasher = Sha256::new();
    for (label, root) in roots {
        let root = root.canonicalize()?;
        update_field(&mut hasher, b'R', label.as_bytes());
        update_field(&mut hasher, b'P', path_bytes(root.as_os_str()));
        let mut entries = fs::read_dir(&root)?.collect::<Result<Vec<_>, _>>()?;
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            hash_tree_entry(&root, &entry.path(), &mut hasher)?;
        }
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn environment_fingerprint() -> io::Result<String> {
    fingerprint_roots(&[
        ("semgrep-uv-tool", Path::new(SEMGREP_ENV_ROOT)),
        ("uv-python-runtime", Path::new(PYTHON_RUNTIME_ROOT)),
    ])
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("repository root is available")
}

fn run_root_for_input(input: &Path) -> io::Result<(PathBuf, PathBuf)> {
    let input = input.canonicalize()?;
    if !input.is_file() || input.metadata()?.len() > MAX_INPUT_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "input must be a regular file no larger than 5 MB",
        ));
    }
    if input.extension().and_then(OsStr::to_str) != Some("py") {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "only one staged Python source file is supported",
        ));
    }

    let in_root = input
        .ancestors()
        .find(|path| path.file_name().and_then(OsStr::to_str) == Some("in"))
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::PermissionDenied,
                "input must be inside a ToolRun in/ directory",
            )
        })?
        .canonicalize()?;
    if !input.starts_with(&in_root) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "input resolves outside the ToolRun in/ directory",
        ));
    }
    let run_root = in_root
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "ToolRun in/ has no parent"))?;
    let run_root = run_root.canonicalize()?;
    Ok((input, run_root.to_path_buf()))
}

fn output_path_in_run(output: &Path, run_root: &Path) -> io::Result<PathBuf> {
    let out_root = run_root.join("out").canonicalize()?;
    if !out_root.starts_with(run_root) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "ToolRun out/ resolves outside the run directory",
        ));
    }
    let output_parent = output
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "output has no parent"))?
        .canonicalize()?;
    if !output_parent.starts_with(&out_root) || output.file_name().is_none() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "output must be inside the ToolRun out/ directory",
        ));
    }
    let output = output_parent.join(output.file_name().unwrap_or_default());
    match fs::symlink_metadata(&output) {
        Ok(_) => {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "output file must not already exist",
            ));
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    Ok(output)
}

fn run_scan(output: &Path, input: &Path) -> io::Result<ExitCode> {
    let actual_environment = environment_fingerprint()?;
    if actual_environment != EXPECTED_ENVIRONMENT_SHA256 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!(
                "Semgrep UV environment identity mismatch: expected {}, measured {}",
                EXPECTED_ENVIRONMENT_SHA256, actual_environment
            ),
        ));
    }

    let rules = repo_root()
        .join("workers/semgrep/rules.yml")
        .canonicalize()?;
    let rules_hash = hash_file(&rules)?;
    if hex_digest(&rules_hash) != EXPECTED_RULES_SHA256 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "local Semgrep rules do not match the pinned identity",
        ));
    }

    let (input, run_root) = run_root_for_input(input)?;
    let output = output_path_in_run(output, &run_root)?;
    let temp_root = run_root.join("tmp");
    fs::create_dir_all(&temp_root)?;
    let temp_root = temp_root.canonicalize()?;
    if !temp_root.starts_with(&run_root) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "ToolRun tmp/ resolves outside the run directory",
        ));
    }
    let cache_home = temp_root.join("semgrep-home");
    let xdg_cache = temp_root.join("semgrep-cache");
    fs::create_dir_all(&cache_home)?;
    fs::create_dir_all(&xdg_cache)?;

    let status = Command::new(SEMGREP_BINARY)
        .args([
            "scan",
            "--config",
            rules.to_str().ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidInput, "rules path is not UTF-8")
            })?,
            "--json",
            "--metrics=off",
            "--disable-version-check",
            "--no-rewrite-rule-ids",
            "--timeout",
            "30",
            "--max-target-bytes",
            "5000000",
            "--jobs",
            "1",
            "--output",
            output.to_str().ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidInput, "output path is not UTF-8")
            })?,
            input.to_str().ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidInput, "input path is not UTF-8")
            })?,
        ])
        .current_dir(run_root.join("in"))
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", &cache_home)
        .env("TMPDIR", &temp_root)
        .env("XDG_CACHE_HOME", &xdg_cache)
        .env("SEMGREP_SEND_METRICS", "off")
        .env("SEMGREP_ENABLE_VERSION_CHECK", "0")
        .status()?;
    Ok(ExitCode::from(status.code().unwrap_or(1) as u8))
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() == 1 && args[0] == "--fingerprint" {
        return match environment_fingerprint() {
            Ok(fingerprint) => {
                println!("{fingerprint}");
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("cannot fingerprint Semgrep environment: {error}");
                ExitCode::FAILURE
            }
        };
    }

    if args.len() != 3 || args[0].to_str() != Some("--output") {
        eprintln!("usage: rip-semgrep-guard --output <ToolRun out/ file> <ToolRun in/ .py file>");
        return ExitCode::from(2);
    }

    match run_scan(Path::new(&args[1]), Path::new(&args[2])) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("Semgrep scan refused or failed: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn environment_fingerprint_detects_content_and_mode_changes() {
        use std::os::unix::fs::PermissionsExt;

        let root =
            std::env::temp_dir().join(format!("rip-semgrep-fingerprint-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("bin")).unwrap();
        let tool = root.join("bin/tool");
        fs::write(&tool, b"version one").unwrap();

        let first = fingerprint_roots(&[("test", &root)]).unwrap();
        fs::write(&tool, b"version two").unwrap();
        let second = fingerprint_roots(&[("test", &root)]).unwrap();
        assert_ne!(first, second);

        fs::set_permissions(&tool, fs::Permissions::from_mode(0o755)).unwrap();
        let third = fingerprint_roots(&[("test", &root)]).unwrap();
        assert_ne!(second, third);
        fs::remove_dir_all(root).unwrap();
    }
}
