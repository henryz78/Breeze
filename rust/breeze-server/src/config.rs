//! breezeweb 服务端配置：CLI 参数 / 环境变量 / 默认值。
//!
//! 优先顺序：命令行 > 环境变量 > 默认值。

use std::collections::BTreeMap;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Map, Value};

/// 默认监听地址：允许局域网内的 C/S 客户端直接连。
pub const DEFAULT_HOST: &str = "0.0.0.0";
/// 默认端口。
pub const DEFAULT_PORT: u16 = 8080;
/// 默认数据目录（相对当前工作目录）。
pub const DEFAULT_DATA_DIR: &str = "./breeze_data";

/// SQLite 数据库文件名，与 Dart 侧保持一致。
pub const DATABASE_FILE_NAME: &str = "breeze.sqlite3";
/// 下载资产根目录名。
pub const DOWNLOADS_DIR_NAME: &str = "downloads";
/// 缓存根目录名（图片 / HTTP 缓存，可安全清理）。
pub const CACHE_DIR_NAME: &str = "cache";
/// 临时文件根目录名（导出中间产物等，可安全清理）。
pub const TEMP_DIR_NAME: &str = "temp";

/// 也可以在管理页面修改的环境变量。
pub const OPTION_NAMES: [&str; 7] = [
    "BREEZE_AI_BASE_URL",
    "BREEZE_AI_MODEL",
    "BREEZE_AI_KEY",
    "BREEZE_AI_EXTRA_BODY",
    "BREEZE_TAVILY_KEY",
    "BREEZE_DOWNLOAD_TARGET",
    "BREEZE_CACHE_LIMIT_MB",
];

/// 这两个地址固定，不读环境变量，只有测试会改。
pub const TAVILY_URL: &str = "BREEZE_TAVILY_URL";
pub const BANGUMI_URL: &str = "BREEZE_BANGUMI_URL";

/// [`OPTION_NAMES`] 的原文，键是环境变量名。
pub type Options = BTreeMap<String, String>;

/// 服务端运行配置。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    pub host: String,
    pub port: u16,
    pub data_dir: PathBuf,
    /// Web 端静态文件目录；为空时只提供 API。
    pub web_dir: Option<PathBuf>,
    /// 登录密码；为空时在网页上首次设置。只能用环境变量传，避免出现在进程列表里。
    pub password: Option<String>,
    /// 关闭登录（仅适合前面已有其它认证的部署）。
    pub auth_disabled: bool,
    /// 前面有反向代理：登录限制按它传来的访客 IP 计算。直接暴露端口时访客可以伪造，不能开。
    pub trust_proxy: bool,
    /// 部署时填的选项；管理页面改过的以页面为准，生效的值从 `SettingsService` 取。
    pub options: Options,
}

/// 从 [`Options`] 解析出来的设置。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// 下载只存到用户自己的设备，不在服务端落盘。
    pub download_to_device: bool,
    /// 图片缓存的字节上限；网页设置里的上限更小时以网页为准。
    pub cache_limit: Option<u64>,
    /// 「AI 找漫画」；没有配置时网页不显示入口。
    pub ai: Option<AiConfig>,
}

impl Settings {
    pub fn parse(options: &Options) -> Result<Self> {
        let raw = |name: &str| options.get(name).map_or("", String::as_str);
        Ok(Self {
            download_to_device: parse_download_target(raw("BREEZE_DOWNLOAD_TARGET"))?,
            cache_limit: parse_cache_limit(raw("BREEZE_CACHE_LIMIT_MB"))?,
            ai: ai_config(options),
        })
    }
}

/// 检查管理页面提交的值；部署时填错只会关掉对应功能，这里直接告诉用户。
pub fn check_option(name: &str, value: &str) -> Result<()> {
    if !OPTION_NAMES.contains(&name) {
        bail!("unknown option: {name}");
    }
    let value = value.trim();
    let is_url = value.starts_with("http://") || value.starts_with("https://");
    match name {
        _ if value.is_empty() => {}
        "BREEZE_DOWNLOAD_TARGET" => {
            parse_download_target(value)?;
        }
        "BREEZE_CACHE_LIMIT_MB" => {
            parse_cache_limit(value)?;
        }
        "BREEZE_AI_BASE_URL" if !is_url => bail!("{name} must start with http:// or https://"),
        "BREEZE_AI_EXTRA_BODY" => {
            serde_json::from_str::<Map<String, Value>>(value)
                .with_context(|| format!("{name} must be a JSON object"))?;
        }
        _ => {}
    }
    Ok(())
}

/// AI 服务的配置。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiConfig {
    /// OpenAI 兼容接口的地址，不含 `/chat/completions`，结尾没有斜杠。
    pub base_url: String,
    pub api_key: String,
    /// 可以选用的模型，至少一个，第一个是默认的。
    pub models: Vec<String>,
    /// 这次请求用的模型。
    pub model: String,
    /// 这次请求要不要先思考再回答；更慢，但复杂的要求可能答得更好。
    pub thinking: bool,
    /// 附加到每个模型请求里的参数，由部署的人填。
    pub extra_body: Map<String, Value>,
    /// 联网搜索（Tavily）的密钥；为空时不联网，只查资料库和漫画源。
    pub tavily_key: Option<String>,
    pub tavily_url: String,
    pub bangumi_url: String,
}

impl AiConfig {
    /// 换成用户选的模型；不在可选范围里的（比如管理员刚取消的）用默认的。
    pub fn using(mut self, model: &str, thinking: bool) -> Self {
        if self.models.iter().any(|name| name == model) {
            self.model = model.to_string();
        }
        self.thinking = thinking;
        self
    }
}

/// 参数解析结果。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ParsedArgs {
    Run(Config),
    Help,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            host: DEFAULT_HOST.to_string(),
            port: DEFAULT_PORT,
            data_dir: PathBuf::from(DEFAULT_DATA_DIR),
            web_dir: None,
            password: None,
            auth_disabled: false,
            trust_proxy: false,
            options: Options::new(),
        }
    }
}

impl Config {
    pub fn new(host: impl Into<String>, port: u16, data_dir: impl Into<PathBuf>) -> Self {
        Self {
            host: host.into(),
            port,
            data_dir: data_dir.into(),
            ..Self::default()
        }
    }

    /// 只读环境变量。
    pub fn from_env() -> Result<Self> {
        let mut config = Self::default();
        if let Ok(host) = std::env::var("BREEZE_HOST") {
            if !host.trim().is_empty() {
                config.host = host.trim().to_string();
            }
        }
        if let Ok(port) = std::env::var("BREEZE_PORT") {
            if !port.trim().is_empty() {
                config.port = parse_port(port.trim())?;
            }
        }
        if let Ok(dir) = std::env::var("BREEZE_DATA_DIR") {
            if !dir.trim().is_empty() {
                config.data_dir = PathBuf::from(dir.trim());
            }
        }
        if let Ok(dir) = std::env::var("BREEZE_WEB_DIR") {
            if !dir.trim().is_empty() {
                config.web_dir = Some(PathBuf::from(dir.trim()));
            }
        }
        config.password = std::env::var("BREEZE_PASSWORD")
            .ok()
            .filter(|password| !password.is_empty());
        if let Ok(flag) = std::env::var("BREEZE_NO_AUTH") {
            config.auth_disabled = parse_flag(&flag);
        }
        if let Ok(flag) = std::env::var("BREEZE_TRUST_PROXY") {
            config.trust_proxy = parse_flag(&flag);
        }
        for name in OPTION_NAMES {
            if let Ok(value) = std::env::var(name) {
                config.options.insert(name.to_string(), value);
            }
        }
        Settings::parse(&config.options)?;
        Ok(config)
    }

    /// 解析命令行参数（`args` 不含程序名）。
    pub fn parse_args<I>(args: I) -> Result<ParsedArgs>
    where
        I: IntoIterator<Item = String>,
    {
        let mut config = Self::from_env()?;
        let mut iter = args.into_iter();
        while let Some(arg) = iter.next() {
            match arg.as_str() {
                "-h" | "--help" => return Ok(ParsedArgs::Help),
                "--host" => {
                    config.host = next_value(&mut iter, "--host")?;
                }
                "--port" => {
                    config.port = parse_port(&next_value(&mut iter, "--port")?)?;
                }
                "--data-dir" => {
                    config.data_dir = PathBuf::from(next_value(&mut iter, "--data-dir")?);
                }
                "--web-dir" => {
                    config.web_dir = Some(PathBuf::from(next_value(&mut iter, "--web-dir")?));
                }
                "--no-auth" => config.auth_disabled = true,
                other if other.starts_with("--web-dir=") => {
                    config.web_dir = Some(PathBuf::from(&other["--web-dir=".len()..]));
                }
                other if other.starts_with("--host=") => {
                    config.host = other["--host=".len()..].to_string();
                }
                other if other.starts_with("--port=") => {
                    config.port = parse_port(&other["--port=".len()..])?;
                }
                other if other.starts_with("--data-dir=") => {
                    config.data_dir = PathBuf::from(&other["--data-dir=".len()..]);
                }
                other => return Err(anyhow!("unknown argument: {other}")),
            }
        }
        if config.host.trim().is_empty() {
            return Err(anyhow!("--host must not be empty"));
        }
        Ok(ParsedArgs::Run(config))
    }

    /// 监听地址；主机名不是 IP 时报错（避免依赖 DNS 解析行为）。
    pub fn socket_addr(&self) -> Result<SocketAddr> {
        let ip: IpAddr = self
            .host
            .parse()
            .with_context(|| format!("{} is not a valid IP address", self.host))?;
        Ok(SocketAddr::new(ip, self.port))
    }

    pub fn database_path(&self) -> PathBuf {
        self.data_dir.join(DATABASE_FILE_NAME)
    }

    pub fn downloads_root(&self) -> PathBuf {
        self.data_dir.join(DOWNLOADS_DIR_NAME)
    }

    /// 缓存根目录（图片 / HTTP 缓存，`POST /api/v1/storage/clear-cache` 会清空它）。
    pub fn cache_root(&self) -> PathBuf {
        self.data_dir.join(CACHE_DIR_NAME)
    }

    /// 临时文件根目录（同样属于缓存类，可安全清空）。
    pub fn temp_root(&self) -> PathBuf {
        self.data_dir.join(TEMP_DIR_NAME)
    }

    /// 建立数据目录（数据库、下载目录与两个缓存类目录都在里面）。
    pub fn ensure_data_dirs(&self) -> Result<()> {
        create_dir(&self.data_dir)?;
        create_dir(&self.downloads_root())?;
        // 预先建好缓存目录，存储统计 / 清理不需要处理「目录不存在」的特例。
        create_dir(&self.cache_root())?;
        create_dir(&self.temp_root())?;
        Ok(())
    }
}

fn create_dir(path: &Path) -> Result<()> {
    std::fs::create_dir_all(path)
        .with_context(|| format!("failed to create data directory {}", path.display()))
}

fn next_value<I>(iter: &mut I, flag: &str) -> Result<String>
where
    I: Iterator<Item = String>,
{
    iter.next()
        .ok_or_else(|| anyhow!("{flag} requires a value"))
        .map(|value| value.trim().to_string())
}

fn parse_port(raw: &str) -> Result<u16> {
    raw.parse::<u16>()
        .with_context(|| format!("invalid port: {raw}"))
}

fn parse_flag(raw: &str) -> bool {
    matches!(raw.trim(), "1" | "true" | "yes")
}

/// 写错时直接报错：悄悄退回默认值会把漫画存进服务器。
fn parse_download_target(raw: &str) -> Result<bool> {
    match raw.trim() {
        "" | "server" => Ok(false),
        "device" => Ok(true),
        other => Err(anyhow!(
            "BREEZE_DOWNLOAD_TARGET must be server or device, got {other}"
        )),
    }
}

fn parse_cache_limit(raw: &str) -> Result<Option<u64>> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(None);
    }
    let megabytes: u32 = raw
        .parse()
        .with_context(|| format!("invalid BREEZE_CACHE_LIMIT_MB: {raw}"))?;
    Ok(Some(u64::from(megabytes) * 1024 * 1024))
}

/// 三项缺一不可。漏填时只关掉这个功能，不影响启动。
fn ai_config(options: &Options) -> Option<AiConfig> {
    let value = |name: &str| {
        options
            .get(name)
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
    };
    let base_url = value("BREEZE_AI_BASE_URL");
    let api_key = value("BREEZE_AI_KEY");
    let mut models: Vec<String> = Vec::new();
    for name in value("BREEZE_AI_MODEL").unwrap_or_default().split(',') {
        let name = name.trim();
        if !name.is_empty() && !models.iter().any(|model| model == name) {
            models.push(name.to_string());
        }
    }
    let model = models.first().cloned();
    if base_url.is_none() && api_key.is_none() && model.is_none() {
        return None;
    }
    let (Some(base_url), Some(api_key), Some(model)) = (base_url, api_key, model) else {
        tracing::warn!(
            "AI is off: BREEZE_AI_BASE_URL, BREEZE_AI_KEY and BREEZE_AI_MODEL must all be set"
        );
        return None;
    };
    let extra_body = value("BREEZE_AI_EXTRA_BODY").map(|raw| serde_json::from_str(&raw));
    if let Some(Err(error)) = &extra_body {
        tracing::warn!("BREEZE_AI_EXTRA_BODY is ignored, it must be a JSON object: {error}");
    }
    Some(AiConfig {
        base_url: base_url.trim_end_matches('/').to_string(),
        api_key,
        models,
        model,
        thinking: false,
        extra_body: extra_body.and_then(Result::ok).unwrap_or_default(),
        tavily_key: value("BREEZE_TAVILY_KEY"),
        tavily_url: value(TAVILY_URL).unwrap_or_else(|| "https://api.tavily.com".to_string()),
        bangumi_url: value(BANGUMI_URL).unwrap_or_else(|| "https://api.bgm.tv".to_string()),
    })
}

pub const USAGE: &str = "\
breeze-server - Breeze 单用户后端服务与 Web 端

USAGE:
    breeze-server [OPTIONS]

OPTIONS:
    --host <HOST>         监听地址，默认 0.0.0.0      [env: BREEZE_HOST]
    --port <PORT>         监听端口，默认 8080        [env: BREEZE_PORT]
    --data-dir <PATH>     数据目录，默认 ./breeze_data [env: BREEZE_DATA_DIR]
    --web-dir <PATH>      Web 端静态文件目录，不填则只提供 API [env: BREEZE_WEB_DIR]
    --no-auth             关闭登录，仅适合前面已有其它认证的部署 [env: BREEZE_NO_AUTH=1]
    -h, --help            打印本帮助

环境变量 BREEZE_PASSWORD 可指定登录密码（至少 8 位）；不设置时在网页上首次访问时设置。
环境变量 BREEZE_TRUST_PROXY=1 让登录限制按反向代理传来的访客 IP 计算；直接暴露端口时不要开。
环境变量 BREEZE_DOWNLOAD_TARGET=device 让下载直接存到用户的设备，不占服务端磁盘；默认 server。
环境变量 BREEZE_CACHE_LIMIT_MB 限制图片缓存占用的磁盘（MB）。
环境变量 BREEZE_AI_BASE_URL、BREEZE_AI_KEY、BREEZE_AI_MODEL 都设置后启用「AI 找漫画」；
BREEZE_AI_MODEL 可以填多个模型，用逗号隔开，第一个是默认的；
BREEZE_TAVILY_KEY 让它可以联网搜索，可不填；
BREEZE_AI_EXTRA_BODY 是附加到模型请求里的参数（JSON 对象），可不填。
";

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn args(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| item.to_string()).collect()
    }

    #[test]
    fn defaults_are_applied() {
        let config = Config::default();
        assert_eq!(config.host, "0.0.0.0");
        assert_eq!(config.port, 8080);
        assert_eq!(config.data_dir, PathBuf::from("./breeze_data"));
    }

    #[test]
    fn parses_flags_and_equals_form() {
        let ParsedArgs::Run(config) = Config::parse_args(args(&[
            "--host",
            "127.0.0.1",
            "--port=9000",
            "--data-dir",
            "/tmp/b",
        ]))
        .unwrap() else {
            panic!("expected run");
        };
        assert_eq!(config.host, "127.0.0.1");
        assert_eq!(config.port, 9000);
        assert_eq!(config.data_dir, PathBuf::from("/tmp/b"));
        assert_eq!(
            config.database_path().file_name().unwrap(),
            "breeze.sqlite3"
        );
        assert_eq!(config.socket_addr().unwrap().port(), 9000);
    }

    #[test]
    fn rejects_bad_input() {
        assert!(Config::parse_args(args(&["--port", "70000"])).is_err());
        assert!(Config::parse_args(args(&["--nope"])).is_err());
        assert!(Config::parse_args(args(&["--host"])).is_err());
        let ParsedArgs::Run(config) = Config::parse_args(args(&["--host", "not-an-ip"])).unwrap()
        else {
            panic!("expected run");
        };
        assert!(config.socket_addr().is_err());
    }

    #[test]
    fn parses_storage_policy() {
        assert!(!parse_download_target("").unwrap());
        assert!(!parse_download_target("server").unwrap());
        assert!(parse_download_target(" device ").unwrap());
        assert!(parse_download_target("devcie").is_err());
        assert_eq!(parse_cache_limit(" ").unwrap(), None);
        assert_eq!(parse_cache_limit("256").unwrap(), Some(256 * 1024 * 1024));
        assert!(parse_cache_limit("256MB").is_err());
    }

    fn options(pairs: &[(&str, &str)]) -> Options {
        pairs
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect()
    }

    #[test]
    fn checks_values_from_the_admin_page() {
        assert!(check_option("BREEZE_CACHE_LIMIT_MB", " 512 ").is_ok());
        assert!(check_option("BREEZE_CACHE_LIMIT_MB", "lots").is_err());
        assert!(check_option("BREEZE_DOWNLOAD_TARGET", "phone").is_err());
        assert!(check_option("BREEZE_AI_BASE_URL", "https://ai.test/v1").is_ok());
        assert!(check_option("BREEZE_AI_BASE_URL", "ai.test/v1").is_err());
        assert!(check_option("BREEZE_AI_EXTRA_BODY", "off").is_err());
        assert!(check_option("BREEZE_AI_EXTRA_BODY", "").is_ok());
        assert!(check_option("BREEZE_PASSWORD", "x").is_err());
    }

    #[test]
    fn ai_needs_address_key_and_model() {
        let read = |pairs: &[(&str, &str)]| ai_config(&options(pairs));
        assert!(read(&[]).is_none());
        assert!(read(&[("BREEZE_AI_KEY", "k"), ("BREEZE_AI_MODEL", "m")]).is_none());
        let ai = read(&[
            ("BREEZE_AI_BASE_URL", " https://ai.test/v1/ "),
            ("BREEZE_AI_KEY", "k"),
            ("BREEZE_AI_MODEL", "m"),
            ("BREEZE_TAVILY_KEY", " "),
        ])
        .unwrap();
        assert_eq!(ai.base_url, "https://ai.test/v1");
        assert_eq!(ai.tavily_key, None);
        assert!(ai.extra_body.is_empty());
    }

    #[test]
    fn ai_model_can_be_chosen_from_the_configured_ones() {
        let read = |models: &str| {
            let url = ("BREEZE_AI_BASE_URL", "https://ai.test/v1");
            let key = ("BREEZE_AI_KEY", "k");
            ai_config(&options(&[url, key, ("BREEZE_AI_MODEL", models)]))
        };
        assert!(read(" , ").is_none());
        let ai = read("a/one, two,,a/one").unwrap();
        assert_eq!(ai.models, ["a/one", "two"]);
        assert_eq!((ai.model.as_str(), ai.thinking), ("a/one", false));
        let chosen = ai.clone().using("two", true);
        assert_eq!((chosen.model.as_str(), chosen.thinking), ("two", true));
        assert_eq!(ai.using("three", false).model, "a/one");
    }

    #[test]
    fn ai_extra_body_must_be_an_object() {
        let extra = |raw: &str| {
            let ai = ai_config(&options(&[
                ("BREEZE_AI_BASE_URL", "https://ai.test/v1"),
                ("BREEZE_AI_KEY", "k"),
                ("BREEZE_AI_MODEL", "m"),
                ("BREEZE_AI_EXTRA_BODY", raw),
            ]));
            Value::Object(ai.unwrap().extra_body)
        };
        assert_eq!(extra(r#"{"a":{"b":1}}"#), json!({ "a": { "b": 1 } }));
        assert_eq!(extra("off"), json!({}));
        assert_eq!(extra("[1]"), json!({}));
    }

    #[test]
    fn help_short_circuits() {
        assert_eq!(
            Config::parse_args(args(&["--help"])).unwrap(),
            ParsedArgs::Help
        );
    }
}
