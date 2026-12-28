//! 管理页面修改的选项。
//!
//! 改动存在 `<data-dir>/settings.json`，不进数据库：里面有密钥，不能随备份、云同步或
//! 数据库 RPC 流出。没有改过的选项用部署时的环境变量，保存后立即生效。

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, PoisonError, RwLock};

use anyhow::Result;
use serde_json::{Value, json};

use crate::config::{Config, OPTION_NAMES, Options, Settings};
use crate::services::auth::{read_file, write_file};

const FILE_NAME: &str = "settings.json";
/// 只能替换、不能查看的选项。
const SECRETS: [&str; 2] = ["BREEZE_AI_KEY", "BREEZE_TAVILY_KEY"];

pub struct SettingsService {
    path: PathBuf,
    /// 部署时的值。
    deployed: Options,
    /// 页面改过的值，以及合并后的结果。
    state: RwLock<(Options, Arc<Settings>)>,
}

impl SettingsService {
    pub fn new(config: &Config) -> Result<Self> {
        let path = config.data_dir.join(FILE_NAME);
        let edited: Options = read_file(&path)?;
        let current = merge(&config.options, &edited)?;
        Ok(Self {
            path,
            deployed: config.options.clone(),
            state: RwLock::new((edited, Arc::new(current))),
        })
    }

    /// 当前生效的设置。
    pub fn current(&self) -> Arc<Settings> {
        let state = self.state.read().unwrap_or_else(PoisonError::into_inner);
        Arc::clone(&state.1)
    }

    /// 一个选项现在的原文，没有填时为空。
    pub fn option(&self, name: &str) -> String {
        let state = self.state.read().unwrap_or_else(PoisonError::into_inner);
        let value = state.0.get(name).or_else(|| self.deployed.get(name));
        value.map_or("", |value| value.trim()).to_string()
    }

    /// 保存改动，`None` 表示恢复部署时的值；调用前要用 `check_option` 检查过。
    pub fn apply(&self, changes: BTreeMap<String, Option<String>>) -> Result<()> {
        let mut state = self.state.write().unwrap_or_else(PoisonError::into_inner);
        let mut edited = state.0.clone();
        for (name, value) in changes {
            match value {
                Some(value) => edited.insert(name, value.trim().to_string()),
                None => edited.remove(&name),
            };
        }
        let current = merge(&self.deployed, &edited)?;
        write_file(&self.path, &edited)?;
        *state = (edited, Arc::new(current));
        Ok(())
    }

    /// 给管理页面看的内容；密钥只说有没有填。
    pub fn describe(&self) -> Value {
        let state = self.state.read().unwrap_or_else(PoisonError::into_inner);
        OPTION_NAMES
            .into_iter()
            .map(|name| {
                let edited = state.0.get(name);
                let value = edited.or_else(|| self.deployed.get(name));
                let value = value.map_or("", String::as_str);
                let mut option = json!({
                    "filled": !value.trim().is_empty(),
                    "edited": edited.is_some(),
                });
                if !SECRETS.contains(&name) {
                    option["value"] = json!(value);
                }
                (name.to_string(), option)
            })
            .collect()
    }
}

fn merge(deployed: &Options, edited: &Options) -> Result<Settings> {
    let mut options = deployed.clone();
    options.extend(edited.clone());
    Settings::parse(&options)
}
