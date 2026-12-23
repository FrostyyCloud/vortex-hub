//! Cliente da API oficial do SteamGridDB. A chave é configurada pelo usuário.
use super::{net, settings};
use anyhow::{bail, Result};
use serde_json::{json, Value};

const BASE: &str = "https://www.steamgriddb.com/api/v2";

fn call(path: &str, key: Option<&str>) -> Result<Value> {
    let key = key.map(str::to_string).unwrap_or_else(|| settings::get().steam_grid_db_key);
    let key = key.trim();
    if key.is_empty() {
        bail!("Configure a chave da API do SteamGridDB em Configurações › SteamGridDB");
    }
    let r = net::get(&format!("{BASE}{path}"), &[("Authorization", &format!("Bearer {key}"))])?;
    match r.status().as_u16() {
        401 | 403 => bail!("Chave da API do SteamGridDB inválida"),
        404 => return Ok(json!([])),
        200..=299 => {}
        n => bail!("SteamGridDB respondeu HTTP {n}"),
    }
    let mut j: Value = r.json()?;
    if j["success"] != true {
        bail!("Falha no SteamGridDB");
    }
    Ok(j["data"].take())
}

pub fn test_key(key: &str) -> Result<()> {
    call("/search/autocomplete/portal", Some(key)).map(drop)
}

#[derive(Clone, Debug)]
pub struct Match {
    pub id: i64,
    /// Nome no SteamGridDB, útil nos registros.
    #[allow(dead_code)]
    pub name: String,
}

#[derive(Clone, Debug)]
pub struct Art {
    pub url: String,
    pub thumb: String,
    pub size: (u32, u32),
    pub author: String,
}

fn game(g: &Value) -> Option<Match> {
    Some(Match { id: g["id"].as_i64()?, name: g["name"].as_str()?.into() })
}

pub fn search(term: &str) -> Result<Vec<Match>> {
    let q: String = term.trim().chars().take(120).collect();
    if q.is_empty() {
        return Ok(vec![]);
    }
    let d = call(&format!("/search/autocomplete/{}", urlencoding::encode(&q)), None)?;
    Ok(d.as_array().into_iter().flatten().filter_map(game).collect())
}

pub fn by_steam_id(appid: i64) -> Option<Match> {
    game(&call(&format!("/games/steam/{appid}"), None).ok()?)
}

pub fn images(id: i64, kind: &str) -> Result<Vec<Art>> {
    let (path, extra) = match kind {
        "cover" => ("grids", "dimensions=600x900,342x482,660x930&"),
        "logo" => ("logos", ""),
        "icon" => ("icons", ""),
        _ => ("heroes", ""),
    };
    let d = call(&format!("/{path}/game/{id}?{extra}types=static&nsfw=false&humor=any"), None)?;
    Ok(d.as_array()
        .into_iter()
        .flatten()
        .filter_map(|i| {
            let url = i["url"].as_str()?.to_string();
            let n = |k: &str| i[k].as_u64().unwrap_or(0) as u32;
            Some(Art {
                thumb: i["thumb"].as_str().unwrap_or(&url).into(),
                size: (n("width"), n("height")),
                author: i["author"]["name"].as_str().unwrap_or("").into(),
                url,
            })
        })
        .collect())
}

pub fn best_image(id: i64, kind: &str) -> Option<String> {
    Some(images(id, kind).ok()?.into_iter().next()?.url)
}
