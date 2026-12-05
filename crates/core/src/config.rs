use std::fmt;
use std::io::Read;
use std::net::SocketAddr;
use std::str::FromStr;

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("missing required environment variable {0}")]
    Missing(&'static str),
    #[error("invalid value for {name}: {reason}")]
    Invalid { name: &'static str, reason: String },
    /// A secret given as a file (`NAME_FILE`). Carries the setting's name, never the path or contents.
    #[error("{setting}: {reason}")]
    SecretFile {
        setting: String,
        reason: &'static str,
    },
}

/// Reads a required variable; empty or whitespace-only counts as missing. A secret may be given as a
/// file instead, see [`checked_var`].
pub fn required(name: &'static str) -> Result<String, ConfigError> {
    checked_var(name)?.ok_or(ConfigError::Missing(name))
}

/// The value of `name`, or `None` if it is unset, empty, or its `NAME_FILE` could not be read.
/// Use [`checked_var`] where the difference matters; this is for lookups that only want a value.
pub fn var(name: &str) -> Option<String> {
    read_var(
        name,
        std::env::var(name).ok(),
        std::env::var(format!("{name}_FILE")).ok(),
    )
    .ok()
    .flatten()
}

/// Like [`var`], but a `NAME_FILE` that cannot be read is an error rather than a missing value.
///
/// A deployment can mount a secret as a file (Docker and Kubernetes put them under `/run/secrets`)
/// and set `NAME_FILE` to its path, so the value never sits in the process environment, where
/// `docker inspect` and crash reports can see it. Setting both `NAME` and `NAME_FILE` is refused:
/// which one wins would be a guess. Diagnostics name the setting and never the path or the contents.
pub fn checked_var(name: &'static str) -> Result<Option<String>, ConfigError> {
    read_var(
        name,
        std::env::var(name).ok(),
        std::env::var(format!("{name}_FILE")).ok(),
    )
}

fn read_var(
    name: &str,
    direct: Option<String>,
    path: Option<String>,
) -> Result<Option<String>, ConfigError> {
    let direct = direct.filter(|value| !value.trim().is_empty());
    let Some(path) = path.filter(|value| !value.trim().is_empty()) else {
        return Ok(direct);
    };
    let invalid = |reason: &'static str| ConfigError::SecretFile {
        setting: format!("{name}_FILE"),
        reason,
    };
    if direct.is_some() {
        return Err(invalid("set this or the plain setting, not both"));
    }
    const MAX_BYTES: u64 = 64 * 1024;
    let mut secret = String::new();
    std::fs::File::open(path.trim())
        .and_then(|file| file.take(MAX_BYTES + 1).read_to_string(&mut secret))
        .map_err(|_| invalid("could not read the file as UTF-8"))?;
    if secret.len() as u64 > MAX_BYTES {
        return Err(invalid("the file is larger than 64 KiB"));
    }
    // Secret files usually end in the newline `echo` added; that is not part of the secret.
    let secret = secret.trim_end_matches(['\n', '\r']);
    Ok((!secret.trim().is_empty()).then(|| secret.to_owned()))
}

/// A keyring can be injected as a value or projected as a file by the deployment's
/// secret manager. Diagnostics name the setting and never include the path or contents.
pub fn keyring_from_env(
    name: &'static str,
    file_name: &'static str,
) -> Result<Option<String>, ConfigError> {
    read_keyring(
        name,
        file_name,
        std::env::var(name).ok(),
        std::env::var(file_name).ok(),
    )
}

fn read_keyring(
    name: &'static str,
    file_name: &'static str,
    direct: Option<String>,
    path: Option<String>,
) -> Result<Option<String>, ConfigError> {
    let direct = direct.filter(|value| !value.trim().is_empty());
    let Some(path) = path.filter(|value| !value.trim().is_empty()) else {
        return Ok(direct);
    };
    let invalid = |reason: &str| ConfigError::Invalid {
        name: file_name,
        reason: reason.into(),
    };
    if direct.is_some() {
        return Err(invalid(&format!("set either this or {name}")));
    }
    const MAX_BYTES: u64 = 64 * 1024;
    let mut ring = String::new();
    std::fs::File::open(path.trim())
        .and_then(|file| file.take(MAX_BYTES + 1).read_to_string(&mut ring))
        .map_err(|_| invalid("could not read the keyring file as UTF-8"))?;
    if ring.trim().is_empty() || ring.len() as u64 > MAX_BYTES {
        return Err(invalid("keyring file must be between 1 byte and 64 KiB"));
    }
    Ok(Some(ring))
}

pub fn parse_or<T>(name: &'static str, default: T) -> Result<T, ConfigError>
where
    T: FromStr,
    T::Err: fmt::Display,
{
    match std::env::var(name) {
        Ok(value) if !value.trim().is_empty() => {
            value
                .trim()
                .parse()
                .map_err(|e: T::Err| ConfigError::Invalid {
                    name,
                    reason: e.to_string(),
                })
        }
        _ => Ok(default),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Environment {
    Development,
    Production,
}

impl Environment {
    pub fn is_production(self) -> bool {
        self == Environment::Production
    }
}

impl FromStr for Environment {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_ascii_lowercase().as_str() {
            "development" | "dev" => Ok(Environment::Development),
            "production" | "prod" => Ok(Environment::Production),
            other => Err(format!("expected development or production, got {other:?}")),
        }
    }
}

/// Settings every service needs. There are deliberately no defaults for connection
/// strings: a service that silently falls back to a dev database in production is worse
/// than one that refuses to start.
#[derive(Clone)]
pub struct Config {
    pub env: Environment,
    pub database_url: String,
    pub redis_url: String,
    pub bind_addr: SocketAddr,
}

impl Config {
    pub fn from_env(default_bind: &str) -> Result<Self, ConfigError> {
        let env = parse_or("APP_ENV", Environment::Development)?;
        let database_url = required("DATABASE_URL")?;
        let redis_url = required("REDIS_URL")?;
        let bind_addr = match std::env::var("BIND_ADDR") {
            Ok(value) if !value.trim().is_empty() => value.trim().to_string(),
            _ => default_bind.to_string(),
        }
        .parse()
        .map_err(|e: std::net::AddrParseError| ConfigError::Invalid {
            name: "BIND_ADDR",
            reason: e.to_string(),
        })?;

        Ok(Self {
            env,
            database_url,
            redis_url,
            bind_addr,
        })
    }
}

impl fmt::Debug for Config {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Config")
            .field("env", &self.env)
            .field("bind_addr", &self.bind_addr)
            .field("database_url", &"<redacted>")
            .field("redis_url", &"<redacted>")
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mounted_keyring_is_exclusive_and_errors_hide_the_path() {
        let fixture = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(fixture.path(), "1:fixture-key\n").unwrap();
        let path = fixture.path().to_str().unwrap().to_owned();
        let read = |direct, path| read_keyring("RING", "RING_FILE", direct, path);
        assert_eq!(
            read(None, Some(path.clone())).unwrap(),
            Some("1:fixture-key\n".into())
        );
        assert!(read(Some("1:other".into()), Some(path)).is_err());
        let missing = "path-with-sensitive-name";
        let error = read(None, Some(missing.into())).unwrap_err();
        assert!(!error.to_string().contains(missing));
    }

    #[test]
    fn a_secret_file_is_read_trimmed_exclusive_and_its_errors_hide_the_path() {
        let fixture = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(fixture.path(), "s3cret-value\r\n").unwrap();
        let path = fixture.path().to_str().unwrap().to_owned();
        assert_eq!(
            read_var("X", None, Some(path.clone())).unwrap(),
            Some("s3cret-value".into())
        );
        // Without a file, the plain variable is used; empty counts as unset.
        assert_eq!(
            read_var("X", Some("plain".into()), None).unwrap(),
            Some("plain".into())
        );
        assert_eq!(read_var("X", Some("  ".into()), None).unwrap(), None);
        assert_eq!(read_var("X", None, Some(String::new())).unwrap(), None);
        // Both set is refused; the message names the setting.
        let both = read_var("X", Some("plain".into()), Some(path)).unwrap_err();
        assert!(both.to_string().contains("X_FILE"));
        // An unreadable file is an error, not a quietly missing value, and does not print the path.
        let missing = "path-with-sensitive-name";
        let error = read_var("X", None, Some(missing.into())).unwrap_err();
        assert!(error.to_string().contains("X_FILE"));
        assert!(!error.to_string().contains(missing));
        // A file with only a newline holds no secret.
        let blank = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(blank.path(), "\n").unwrap();
        let blank = blank.path().to_str().unwrap().to_owned();
        assert_eq!(read_var("X", None, Some(blank)).unwrap(), None);
    }

    #[test]
    fn environment_parses_known_values_only() {
        assert_eq!(
            "production".parse::<Environment>(),
            Ok(Environment::Production)
        );
        assert_eq!("DEV".parse::<Environment>(), Ok(Environment::Development));
        assert!("staging".parse::<Environment>().is_err());
    }

    #[test]
    fn debug_output_never_contains_connection_strings() {
        let config = Config {
            env: Environment::Development,
            database_url: "postgres://user:hunter2@db/zeno".into(),
            redis_url: "redis://:hunter2@cache".into(),
            bind_addr: "127.0.0.1:8080".parse().unwrap(),
        };
        assert!(!format!("{config:?}").contains("hunter2"));
    }
}
