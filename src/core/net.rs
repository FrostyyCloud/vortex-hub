//! Requisições https. Nenhum dado do usuário é enviado.
use anyhow::{bail, Result};
use reqwest::blocking::{Client, Response};
use serde_json::Value;
use std::io::Read;
use std::sync::OnceLock;
use std::time::Duration;

static CLIENT: OnceLock<Client> = OnceLock::new();

fn client() -> &'static Client {
    CLIENT.get_or_init(|| {
        Client::builder()
            .user_agent("VortexHub/2.0")
            .timeout(Duration::from_secs(20))
            .connect_timeout(Duration::from_secs(8))
            .https_only(true)
            .build()
            .expect("cliente https")
    })
}

pub fn get(url: &str, headers: &[(&str, &str)]) -> Result<Response> {
    let mut r = client().get(url);
    for (k, v) in headers {
        r = r.header(*k, *v);
    }
    // Sem o endereço na mensagem: os registros ficam curtos.
    Ok(r.send().map_err(|e| e.without_url())?)
}

pub fn json(url: &str) -> Result<Value> {
    let r = get(url, &[])?;
    if !r.status().is_success() {
        bail!("HTTP {}", r.status().as_u16());
    }
    Ok(r.json()?)
}

/// Baixa com limite de tamanho aplicado durante a leitura.
pub fn bytes(url: &str, max: u64) -> Result<(Vec<u8>, String)> {
    let r = get(url, &[])?;
    if !r.status().is_success() {
        bail!("HTTP {}", r.status().as_u16());
    }
    let ct = r.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let mut buf = Vec::new();
    r.take(max + 1).read_to_end(&mut buf)?;
    if buf.len() as u64 > max {
        bail!("Arquivo grande demais");
    }
    Ok((buf, ct))
}
