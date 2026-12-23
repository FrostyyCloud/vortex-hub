//! Verifica atualizações em um canal escolhido pelo usuário: um repositório do GitHub ou um
//! JSON no formato `{ "version", "url", "notes" }`. Nada é baixado nem instalado sozinho.
use super::{net, settings};
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

fn parts(v: &str) -> Vec<u64> {
    let mut p: Vec<u64> = v.trim_start_matches(['v', 'V']).split(['.', '-']).map(|x| x.parse().unwrap_or(0)).collect();
    while p.last() == Some(&0) {
        p.pop();
    }
    p
}

fn newer(a: &str, b: &str) -> bool {
    parts(a) > parts(b)
}

fn latest(feed: &str) -> Result<Value> {
    let Some(rest) = feed.strip_prefix("https://") else { bail!("O canal precisa usar https") };
    if let Some(repo) = rest.strip_prefix("github.com/") {
        let mut p = repo.trim_end_matches('/').trim_end_matches(".git").split('/');
        if let (Some(owner), Some(name), None) = (p.next(), p.next(), p.next()) {
            let j = net::json(&format!("https://api.github.com/repos/{}/{}/releases/latest", urlencoding::encode(owner), urlencoding::encode(name)))?;
            return Ok(json!({ "version": j["tag_name"], "url": j["html_url"], "notes": j["body"] }));
        }
    }
    net::json(feed)
}

#[derive(Clone, Debug)]
pub struct Update {
    pub version: String,
    pub available: bool,
    pub url: Option<String>,
}

pub fn check() -> Result<Update> {
    let feed = settings::get().update_feed_url.trim().to_string();
    if feed.is_empty() {
        bail!("Nenhum canal de atualização configurado");
    }
    let j = latest(&feed)?;
    let v = j["version"].as_str().context("Resposta sem campo \"version\"")?;
    Ok(Update { available: newer(v, VERSION), version: v.into(), url: j["url"].as_str().filter(|u| u.starts_with("https://")).map(Into::into) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions() {
        assert!(newer("v2.10.0", "2.9.9"));
        assert!(!newer("2.0", "2.0.0"));
        assert!(!newer("1.9.9", "2.0.0"));
    }
}
