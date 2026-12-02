//! The Rust port of `core_tools.py`.
//!
//! Replace each `unimplemented!` with the port of the source function. Return `Err` where
//! the source throws or raises: the caller gets an error there too. After changing a
//! signature, run `rust-anything refresh` to regenerate the bindings. `rust-anything diff` checks
//! behavior against what the source recorded.

#![forbid(unsafe_code)]

use md5::{Digest, Md5};
use serde_json::Value;
use sha1::Sha1;
use sha2::{Sha256, Sha512};
use std::fs::File;
use std::io::Read;

const CHUNK_SIZE: usize = 1024 * 1024;
const ALLOWED_ALGORITHMS: &str = "('sha256', 'sha1', 'sha512', 'md5')";

enum SupportedAlgorithm {
    Sha256,
    Sha1,
    Sha512,
    Md5,
}

/// Port of `file_digest` (`core_tools.py:101`).
pub fn file_digest(path: Value, algorithm: Value) -> Result<Value, String> {
    let Some(algorithm) = algorithm.as_str() else {
        return Err(format!(
            "ValueError: algorithm not allowed: {} (one of {ALLOWED_ALGORITHMS})",
            python_repr(&algorithm)
        ));
    };

    let algorithm = match algorithm {
        "sha256" => SupportedAlgorithm::Sha256,
        "sha1" => SupportedAlgorithm::Sha1,
        "sha512" => SupportedAlgorithm::Sha512,
        "md5" => SupportedAlgorithm::Md5,
        _ => {
            return Err(format!(
                "ValueError: algorithm not allowed: {} (one of {ALLOWED_ALGORITHMS})",
                python_repr(&Value::String(algorithm.to_string()))
            ));
        }
    };

    let Some(path) = path.as_str() else {
        return Err(format!(
            "TypeError: expected str, bytes or os.PathLike object, not {}",
            python_type_name(&path)
        ));
    };

    if path.contains('\0') {
        return Err("ValueError: embedded null byte".to_string());
    }

    let file = File::open(path).map_err(|error| io_error(path, error))?;
    let digest = match algorithm {
        SupportedAlgorithm::Sha256 => digest_file::<Sha256>(file, path)?,
        SupportedAlgorithm::Sha1 => digest_file::<Sha1>(file, path)?,
        SupportedAlgorithm::Sha512 => digest_file::<Sha512>(file, path)?,
        SupportedAlgorithm::Md5 => digest_file::<Md5>(file, path)?,
    };
    Ok(Value::String(digest))
}

fn digest_file<D: Digest + Default>(mut file: File, path: &str) -> Result<String, String> {
    let mut hasher = D::default();
    let mut buffer = [0; CHUNK_SIZE];
    loop {
        let count = file
            .read(&mut buffer)
            .map_err(|error| io_error(path, error))?;
        if count == 0 {
            break;
        }
        hasher.update(&buffer[..count]);
    }
    let mut hex = String::new();
    for byte in hasher.finalize() {
        push_hex(&mut hex, u32::from(byte), 2);
    }
    Ok(hex)
}

fn push_hex(result: &mut String, value: u32, digits: usize) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    for shift in (0..digits).rev() {
        result.push(HEX[((value >> (shift * 4)) & 0x0f) as usize] as char);
    }
}

fn io_error(path: &str, error: std::io::Error) -> String {
    let errno = error.raw_os_error().unwrap_or(5);
    let (kind, message) = match errno {
        2 => ("FileNotFoundError", "No such file or directory"),
        13 => ("PermissionError", "Permission denied"),
        20 => ("NotADirectoryError", "Not a directory"),
        21 => ("IsADirectoryError", "Is a directory"),
        36 => ("OSError", "File name too long"),
        _ => ("OSError", "Input/output error"),
    };
    format!(
        "{kind}: [Errno {errno}] {message}: {}",
        python_string_repr(path)
    )
}

fn python_type_name(value: &Value) -> &'static str {
    match value {
        Value::Null => "NoneType",
        Value::Bool(_) => "bool",
        Value::Number(number) if number.is_i64() || number.is_u64() => "int",
        Value::Number(_) => "float",
        Value::String(_) => "str",
        Value::Array(_) => "list",
        Value::Object(_) => "dict",
    }
}

fn python_repr(value: &Value) -> String {
    match value {
        Value::Null => "None".to_string(),
        Value::Bool(true) => "True".to_string(),
        Value::Bool(false) => "False".to_string(),
        Value::Number(number) => number.to_string(),
        Value::String(text) => python_string_repr(text),
        Value::Array(values) => format!(
            "[{}]",
            values
                .iter()
                .map(python_repr)
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Value::Object(values) => format!(
            "{{{}}}",
            values
                .iter()
                .map(|(key, value)| format!("{}: {}", python_string_repr(key), python_repr(value)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

fn python_string_repr(value: &str) -> String {
    let quote = if value.contains('\'') && !value.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut result = String::with_capacity(value.len() + 2);
    result.push(quote);
    for ch in value.chars() {
        match ch {
            '\\' => result.push_str("\\\\"),
            '\n' => result.push_str("\\n"),
            '\r' => result.push_str("\\r"),
            '\t' => result.push_str("\\t"),
            ch if ch == quote => {
                result.push('\\');
                result.push(ch);
            }
            ch if ch.is_control() && (ch as u32) <= 0xff => {
                result.push_str("\\x");
                push_hex(&mut result, ch as u32, 2);
            }
            ch if ch.is_control() && (ch as u32) <= 0xffff => {
                result.push_str("\\u");
                push_hex(&mut result, ch as u32, 4);
            }
            ch if ch.is_control() => {
                result.push_str("\\U");
                push_hex(&mut result, ch as u32, 8);
            }
            ch => result.push(ch),
        }
    }
    result.push(quote);
    result
}

#[cfg(test)]
mod tests {
    use super::{CHUNK_SIZE, file_digest};
    use serde_json::json;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT_FILE: AtomicUsize = AtomicUsize::new(0);

    fn fixture_path() -> PathBuf {
        std::env::temp_dir().join(format!(
            "rip-core-hash-{}-{}",
            std::process::id(),
            NEXT_FILE.fetch_add(1, Ordering::Relaxed)
        ))
    }

    #[test]
    fn matches_python_hashlib_for_empty_and_multi_chunk_files() {
        let path = fixture_path();
        fs::write(&path, []).unwrap();
        for (algorithm, expected) in [
            (
                "sha256",
                "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
            ),
            ("sha1", "da39a3ee5e6b4b0d3255bfef95601890afd80709"),
            (
                "sha512",
                concat!(
                    "cf83e1357eefb8bdf1542850d66d8007d620e4050b5715dc83f4a921d36ce9ce",
                    "47d0d13c5d85f2b0ff8318d2877eec2f63b931bd47417a81a538327af927da3e"
                ),
            ),
            ("md5", "d41d8cd98f00b204e9800998ecf8427e"),
        ] {
            assert_eq!(
                file_digest(json!(path.to_string_lossy()), json!(algorithm)).unwrap(),
                json!(expected)
            );
        }

        let payload = (0..CHUNK_SIZE + 17)
            .map(|index| (index % 251) as u8)
            .collect::<Vec<_>>();
        fs::write(&path, payload).unwrap();
        for (algorithm, expected) in [
            (
                "sha256",
                "f4bf9b8dec6e3e28b2ec33266145d244fe97a6bce1ec054ace053bab67d2ef9a",
            ),
            ("sha1", "bd7123a80ee0c4c4dea277119f4d2f635a6cb403"),
            (
                "sha512",
                "d9d9b06ceea99b5ac8060662c967849bbcc90a268b57d0a56ce7c4e791a12fdb6a84ea0579602dfa7d6a5d4ddb8a64a093eb34353e560e648d61f4854b0743b2",
            ),
            ("md5", "1c87849f884e325d177337d28e8c131e"),
        ] {
            assert_eq!(
                file_digest(json!(path.to_string_lossy()), json!(algorithm)).unwrap(),
                json!(expected)
            );
        }
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn preserves_invalid_algorithm_and_missing_file_errors() {
        let path = fixture_path();
        let error = file_digest(json!(path.to_string_lossy()), json!("sha3_256")).unwrap_err();
        assert_eq!(
            error,
            "ValueError: algorithm not allowed: 'sha3_256' (one of ('sha256', 'sha1', 'sha512', 'md5'))"
        );

        let error = file_digest(json!(path.to_string_lossy()), json!("sha256")).unwrap_err();
        assert!(error.starts_with("FileNotFoundError: [Errno 2] No such file or directory: "));
    }
}
