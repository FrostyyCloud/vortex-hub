//! Jogos da conta Steam, lidos apenas dos dados locais do cliente (nenhuma senha ou login é usado):
//! o cache de artes lista os itens da biblioteca e o `localconfig.vdf` guarda o tempo de jogo.
//! Nome e tipo vêm da API pública da loja e ficam guardados no banco.
use super::steam::is_tool;
use crate::core::types::{Detected, ImageSet};
use crate::core::win::{self, vnum, vobj, vstr};
use crate::core::{db, meta, now};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
struct StoreInfo {
    name: String,
    /// 0 = jogo na API da loja.
    #[serde(rename = "type")]
    kind: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    cover: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    hero: Option<String>,
    checked_at: i64,
}

pub struct Played {
    pub minutes: i64,
    pub last: Option<i64>,
}

const CACHE_KEY: &str = "steamStoreInfo";
const DAY: i64 = 86_400_000;
const ASSETS: &str = "https://shared.cloudflare.steamstatic.com/store_item_assets/";

/// Pasta de userdata da conta usada por último.
fn active_account(root: &Path) -> Option<String> {
    let v = win::parse_vdf(&win::read_text(root.join("config\\loginusers.vdf")).ok()?);
    let (id, _) = vobj(&v, &["users"])?
        .iter()
        .filter_map(|(id, u)| Some((id.parse::<u64>().ok()?, u.as_object()?)))
        .max_by_key(|(_, u)| (vstr(u, "mostrecent") == "1", vnum(u, "timestamp")))?;
    Some(id.checked_sub(76_561_197_960_265_728)?.to_string())
}

pub fn playtimes(root: &Path) -> HashMap<i64, Played> {
    let read = || {
        let f = root.join("userdata").join(active_account(root)?).join("config\\localconfig.vdf");
        let v = win::parse_vdf(&win::read_text(f).ok()?);
        let apps = vobj(&v, &["userlocalconfigstore", "software", "valve", "steam", "apps"])?;
        Some(
            apps.iter()
                .filter_map(|(id, a)| {
                    let (id, a) = (id.parse().ok()?, a.as_object()?);
                    let (minutes, last) = (vnum(a, "playtime"), vnum(a, "lastplayed"));
                    (minutes > 0 || last > 0).then(|| (id, Played { minutes, last: (last > 0).then_some(last * 1000) }))
                })
                .collect(),
        )
    };
    read().unwrap_or_default()
}

fn library_ids(root: &Path) -> BTreeSet<i64> {
    win::list(root.join("appcache\\librarycache")).iter().filter_map(|n| n.split('_').next()?.parse().ok()).collect()
}

/// Consulta a loja só para itens novos ou vencidos.
fn resolve(ids: &[i64]) -> BTreeMap<String, Option<StoreInfo>> {
    let mut cache: BTreeMap<String, Option<StoreInfo>> = db::kv_get(CACHE_KEY).unwrap_or_default();
    let at = now();
    let need: Vec<i64> = ids
        .iter()
        .copied()
        .filter(|id| match cache.get(&id.to_string()) {
            None => true,
            Some(None) => false,
            Some(Some(c)) => at - c.checked_at > if c.kind == 0 { 30 * DAY } else { 7 * DAY },
        })
        .collect();
    if need.is_empty() {
        return cache;
    }
    for b in need.chunks(50) {
        let items = match meta::store_items(b) {
            Ok(i) => i,
            Err(e) => {
                crate::warning!("scan", "Steam (conta): não foi possível consultar a loja: {e:#}");
                break;
            }
        };
        for id in b {
            let it = items.iter().find(|x| x["id"].as_i64() == Some(*id));
            cache.insert(id.to_string(), Some(it.and_then(|x| info(x, at)).unwrap_or(StoreInfo { kind: -1, checked_at: at, ..Default::default() })));
        }
    }
    if let Err(e) = db::kv_set(CACHE_KEY, &cache) {
        crate::warning!("scan", "Cache da loja: {e}");
    }
    cache
}

fn info(x: &Value, at: i64) -> Option<StoreInfo> {
    let name = x["name"].as_str().map(str::trim).filter(|n| !n.is_empty() && x["success"] == 1)?;
    let a = &x["assets"];
    let url = |keys: [&str; 2]| {
        let file = keys.iter().find_map(|k| a[*k].as_str())?;
        Some(format!("{ASSETS}{}", a["asset_url_format"].as_str()?.replace("${FILENAME}", file)))
    };
    Some(StoreInfo {
        name: name.into(),
        // A API omite o campo quando o valor é 0 em algumas respostas; sem ele não dá para afirmar o tipo.
        kind: x["type"].as_i64().unwrap_or(-1),
        cover: url(["library_capsule_2x", "library_capsule"]),
        hero: url(["library_hero_2x", "library_hero"]),
        checked_at: at,
    })
}

pub fn games(root: &Path, installed: &HashSet<i64>, times: &HashMap<i64, Played>) -> Vec<Detected> {
    let mut ids = library_ids(root);
    ids.extend(times.keys());
    let ids: Vec<i64> = ids.into_iter().filter(|id| *id > 0 && !installed.contains(id) && !is_tool(*id)).collect();
    let info = resolve(&ids);
    ids.iter()
        .filter_map(|id| {
            // DLCs, ferramentas, trilhas sonoras e itens fora da loja ficam de fora.
            let s = info.get(&id.to_string())?.as_ref().filter(|s| s.kind == 0 && !s.name.is_empty())?;
            let t = times.get(id);
            Some(Detected {
                platform: "steam",
                id: id.to_string(),
                name: s.name.clone(),
                steam_app_id: Some(*id),
                account_only: true,
                remote: ImageSet { cover: s.cover.clone(), hero: s.hero.clone(), ..Default::default() },
                playtime_sec: t.map_or(0, |t| t.minutes * 60),
                last_played: t.and_then(|t| t.last),
                extra: json!({ "accountSource": "steam-local" }).as_object().cloned().unwrap_or_default(),
                ..Default::default()
            })
        })
        .collect()
}
