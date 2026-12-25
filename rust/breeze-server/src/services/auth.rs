//! 单用户密码登录。
//!
//! 凭据单独存放在 `<data-dir>/auth.json`，不进数据库，因此不会随备份、云同步或
//! 数据库 RPC 流出。忘记密码时停掉服务删除这个文件，即可重新设置（不影响数据）。
//!
//! - 密码只存 argon2 哈希，会话令牌只存 SHA-256，文件泄露也不能直接登录；
//! - 浏览器用 HttpOnly Cookie，原生 App 用 `Authorization: Bearer`；
//! - 环境变量 `BREEZE_PASSWORD` 优先，改了它之后旧会话全部失效。

use std::collections::HashMap;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use argon2::Argon2;
use argon2::password_hash::rand_core::{OsRng, RngCore};
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use axum::http::{HeaderMap, header};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::sync::watch;

use crate::config::Config;
use crate::db::plugins::now_millis;

pub const COOKIE_NAME: &str = "breeze_session";
pub const MIN_PASSWORD_LENGTH: usize = 8;
const FILE_NAME: &str = "auth.json";

/// 会话闲置多久后失效。
const SESSION_IDLE: Duration = Duration::from_secs(90 * 24 * 60 * 60);
/// 活跃时间的落盘间隔，避免每个请求都写文件。
const TOUCH_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);
const MAX_SESSIONS: usize = 100;
/// 同一来源在窗口期内允许的失败次数。
const MAX_FAILURES: u32 = 10;
const FAILURE_WINDOW: Duration = Duration::from_secs(60);

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct AuthFile {
    password_hash: Option<String>,
    sessions: Vec<Session>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Session {
    token_hash: String,
    last_seen_at: i64,
}

impl Session {
    fn is_valid(&self, now: i64) -> bool {
        now - self.last_seen_at < millis(SESSION_IDLE)
    }
}

/// 登录失败的原因。
#[derive(Debug)]
pub enum LoginError {
    WrongPassword,
    /// 失败太多次，稍后再试。
    TooManyAttempts,
    /// 还没有设置密码。
    NotConfigured,
    Internal(anyhow::Error),
}

pub struct AuthService {
    path: PathBuf,
    disabled: bool,
    /// 密码由环境变量指定，不能在网页里修改。
    managed: bool,
    data: Mutex<AuthFile>,
    failures: Mutex<HashMap<Option<IpAddr>, (u32, Instant)>>,
    /// argon2 每次要占用约 20MB 内存，逐个计算。
    hashing: tokio::sync::Mutex<()>,
    /// 有会话被注销时变化，长连接据此重新检查。
    revoked: watch::Sender<()>,
}

impl AuthService {
    pub fn new(config: &Config) -> Result<Self> {
        let path = config.data_dir.join(FILE_NAME);
        let mut data = read_file(&path)?;
        if let Some(password) = &config.password {
            validate(password)?;
            let unchanged = data
                .password_hash
                .as_deref()
                .is_some_and(|hash| verify(password, hash));
            if !unchanged {
                data = AuthFile {
                    password_hash: Some(hash_password(password)?),
                    sessions: Vec::new(),
                };
                write_file(&path, &data)?;
            }
        }
        Ok(Self {
            path,
            disabled: config.auth_disabled,
            managed: config.password.is_some(),
            data: Mutex::new(data),
            failures: Mutex::default(),
            hashing: tokio::sync::Mutex::default(),
            revoked: watch::Sender::new(()),
        })
    }

    /// 是否需要登录。
    pub fn is_required(&self) -> bool {
        !self.disabled
    }

    pub fn is_managed(&self) -> bool {
        self.managed
    }

    pub fn is_configured(&self) -> bool {
        self.lock().password_hash.is_some()
    }

    /// 请求是否带着有效会话（关闭鉴权时恒为真）。
    pub fn is_authorized(&self, headers: &HeaderMap) -> bool {
        if self.disabled {
            return true;
        }
        let Some(token) = token_of(headers) else {
            return false;
        };
        let token_hash = hash_token(token);
        let now = now_millis();
        let mut data = self.lock();
        let Some(session) = data
            .sessions
            .iter_mut()
            .find(|session| session.token_hash == token_hash && session.is_valid(now))
        else {
            return false;
        };
        if now - session.last_seen_at >= millis(TOUCH_INTERVAL) {
            session.last_seen_at = now;
            if let Err(error) = write_file(&self.path, &data) {
                tracing::warn!("failed to persist session activity: {error:#}");
            }
        }
        true
    }

    /// 首次设置密码并登录；已经设置过时报错。
    pub async fn setup(&self, password: String) -> Result<String> {
        let hash = self.hash(password).await?;
        let mut data = self.lock();
        if data.password_hash.is_some() {
            bail!("the password has already been set");
        }
        data.password_hash = Some(hash);
        self.open_session(&mut data)
    }

    pub async fn login(
        &self,
        password: String,
        client: Option<IpAddr>,
    ) -> Result<String, LoginError> {
        self.check(password, client).await?;
        self.open_session(&mut self.lock())
            .map_err(LoginError::Internal)
    }

    /// 修改密码：其它设备全部退出，返回当前设备的新令牌。
    pub async fn change_password(
        &self,
        current: String,
        new: String,
        client: Option<IpAddr>,
    ) -> Result<String, LoginError> {
        self.check(current, client).await?;
        let hash = self.hash(new).await.map_err(LoginError::Internal)?;
        let token = {
            let mut data = self.lock();
            data.password_hash = Some(hash);
            data.sessions.clear();
            self.open_session(&mut data).map_err(LoginError::Internal)?
        };
        self.revoked.send_replace(());
        Ok(token)
    }

    pub fn logout(&self, headers: &HeaderMap) -> Result<()> {
        let Some(token) = token_of(headers) else {
            return Ok(());
        };
        let token_hash = hash_token(token);
        {
            let mut data = self.lock();
            data.sessions
                .retain(|session| session.token_hash != token_hash);
            write_file(&self.path, &data)?;
        }
        self.revoked.send_replace(());
        Ok(())
    }

    pub fn subscribe_revoked(&self) -> watch::Receiver<()> {
        self.revoked.subscribe()
    }

    async fn check(&self, password: String, client: Option<IpAddr>) -> Result<(), LoginError> {
        let _permit = self.hashing.lock().await;
        if self.is_throttled(client) {
            return Err(LoginError::TooManyAttempts);
        }
        let hash = self
            .lock()
            .password_hash
            .clone()
            .ok_or(LoginError::NotConfigured)?;
        let matches = tokio::task::spawn_blocking(move || verify(&password, &hash))
            .await
            .map_err(|error| LoginError::Internal(error.into()))?;
        let mut failures = lock(&self.failures);
        if matches {
            failures.remove(&client);
            return Ok(());
        }
        let now = Instant::now();
        failures.retain(|_, (_, since)| now - *since < FAILURE_WINDOW);
        failures.entry(client).or_insert((0, now)).0 += 1;
        Err(LoginError::WrongPassword)
    }

    fn is_throttled(&self, client: Option<IpAddr>) -> bool {
        lock(&self.failures)
            .get(&client)
            .is_some_and(|(count, since)| {
                *count >= MAX_FAILURES && since.elapsed() < FAILURE_WINDOW
            })
    }

    async fn hash(&self, password: String) -> Result<String> {
        validate(&password)?;
        let _permit = self.hashing.lock().await;
        tokio::task::spawn_blocking(move || hash_password(&password)).await?
    }

    fn open_session(&self, data: &mut AuthFile) -> Result<String> {
        let mut bytes = [0_u8; 32];
        OsRng.fill_bytes(&mut bytes);
        let token = hex(&bytes);
        let now = now_millis();
        data.sessions.retain(|session| session.is_valid(now));
        if data.sessions.len() >= MAX_SESSIONS {
            data.sessions.sort_by_key(|session| session.last_seen_at);
            data.sessions.remove(0);
        }
        data.sessions.push(Session {
            token_hash: hash_token(&token),
            last_seen_at: now,
        });
        write_file(&self.path, data)?;
        Ok(token)
    }

    fn lock(&self) -> MutexGuard<'_, AuthFile> {
        lock(&self.data)
    }
}

/// 登录后下发的 Cookie；反代终止 TLS 时靠 `X-Forwarded-Proto` 判断要不要 `Secure`。
pub fn session_cookie(token: &str, headers: &HeaderMap) -> String {
    let max_age = if token.is_empty() {
        0
    } else {
        SESSION_IDLE.as_secs()
    };
    let secure = headers
        .get("x-forwarded-proto")
        .is_some_and(|proto| proto.as_bytes().eq_ignore_ascii_case(b"https"));
    format!(
        "{COOKIE_NAME}={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age={max_age}{}",
        if secure { "; Secure" } else { "" }
    )
}

/// 请求携带的会话令牌：`Authorization: Bearer` 优先，其次 Cookie。
pub fn token_of(headers: &HeaderMap) -> Option<&str> {
    let bearer = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .map(str::trim);
    bearer
        .or_else(|| {
            headers
                .get_all(header::COOKIE)
                .iter()
                .filter_map(|value| value.to_str().ok())
                .flat_map(|value| value.split(';'))
                .filter_map(|pair| pair.trim().split_once('='))
                .find(|(name, _)| *name == COOKIE_NAME)
                .map(|(_, token)| token)
        })
        .filter(|token| !token.is_empty())
}

fn validate(password: &str) -> Result<()> {
    if password.chars().count() < MIN_PASSWORD_LENGTH {
        bail!("the password must have at least {MIN_PASSWORD_LENGTH} characters");
    }
    Ok(())
}

fn hash_password(password: &str) -> Result<String> {
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|hash| hash.to_string())
        .map_err(|error| anyhow!("failed to hash password: {error}"))
}

fn verify(password: &str, hash: &str) -> bool {
    PasswordHash::new(hash).is_ok_and(|hash| {
        Argon2::default()
            .verify_password(password.as_bytes(), &hash)
            .is_ok()
    })
}

fn hash_token(token: &str) -> String {
    hex(&Sha256::digest(token.as_bytes()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn millis(duration: Duration) -> i64 {
    i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn read_file(path: &Path) -> Result<AuthFile> {
    match std::fs::read(path) {
        // 文件损坏时直接报错退出，而不是当成「还没设置密码」放任何人重设。
        Ok(bytes) => serde_json::from_slice(&bytes)
            .with_context(|| format!("{} is corrupted", path.display())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(AuthFile::default()),
        Err(error) => Err(error).with_context(|| format!("failed to read {}", path.display())),
    }
}

/// 先写临时文件再替换；仅当前系统用户可读写。
fn write_file(path: &Path, data: &AuthFile) -> Result<()> {
    use std::io::Write;

    let temporary = path.with_extension("json.tmp");
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options
        .open(&temporary)
        .with_context(|| format!("failed to write {}", temporary.display()))?;
    file.write_all(&serde_json::to_vec(data)?)?;
    file.sync_all()?;
    std::fs::rename(&temporary, path)
        .with_context(|| format!("failed to replace {}", path.display()))
}
