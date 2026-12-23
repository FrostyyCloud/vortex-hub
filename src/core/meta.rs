//! Descrições e artes automáticas, em uma fila de segundo plano.
use super::types::{Game, ImageSet};
use super::{db, events, images, library, net, now, settings, sgdb};
use anyhow::Result;
use parking_lot::{Condvar, Mutex};
use regex::Regex;
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::path::Path;
use std::sync::{LazyLock, Once};
use std::time::Duration;

const DAY: i64 = 86_400_000;

fn nap(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

/// Converte o HTML da loja em texto simples: a interface nunca renderiza HTML remoto.
fn html_to_text(v: &Value) -> Option<String> {
    static RULES: LazyLock<Vec<(Regex, &str)>> = LazyLock::new(|| {
        [
            (r"(?i)<\s*br\s*/?>", "\n"),
            (r"(?i)</(p|h\d|li|div)>", "\n"),
            (r"(?i)<li[^>]*>", "• "),
            (r"<[^>]+>", ""),
            (r"&quot;", "\""),
            (r"&#39;", "'"),
            (r"&lt;", "<"),
            (r"&gt;", ">"),
            (r"&nbsp;", " "),
            (r"&amp;", "&"),
            (r"[ \t]+\n", "\n"),
            (r"\n{3,}", "\n\n"),
        ]
        .into_iter()
        .map(|(p, r)| (Regex::new(p).unwrap(), r))
        .collect()
    });
    let t = RULES.iter().fold(v.as_str()?.to_string(), |t, (re, r)| re.replace_all(&t, *r).into_owned());
    Some(t.trim().to_string()).filter(|t| !t.is_empty())
}

fn steam_details(appid: i64, lang: &str) -> Result<Option<Value>> {
    let l = if lang == "pt-BR" { "brazilian" } else { "english" };
    let mut j = net::json(&format!("https://store.steampowered.com/api/appdetails?appids={appid}&l={l}&cc=br"))?;
    let e = &mut j[appid.to_string()];
    Ok((e["success"] == true).then(|| e["data"].take()))
}

/// Comparação por nome: idêntico, ou com prefixo/sufixo de franquia entre os 3 primeiros resultados.
fn match_name<'a>(target: &str, items: impl Iterator<Item = (i64, &'a str)>) -> Option<i64> {
    let t = super::win::norm(target);
    let items: Vec<_> = items.map(|(id, n)| (id, super::win::norm(n))).collect();
    if let Some((id, _)) = items.iter().find(|(_, n)| *n == t && !t.is_empty()) {
        return Some(*id);
    }
    if t.len() < 8 {
        return None;
    }
    items.iter().take(3).find(|(_, n)| n.ends_with(&t) || (n.starts_with(&t) && n.len() - t.len() <= 20)).map(|(id, _)| *id)
}

fn steam_id_by_name(name: &str) -> Result<Option<i64>> {
    let j = net::json(&format!("https://store.steampowered.com/api/storesearch/?term={}&l=english&cc=us", urlencoding::encode(name)))?;
    let items = j["items"].as_array().cloned().unwrap_or_default();
    Ok(match_name(name, items.iter().filter_map(|i| Some((i["id"].as_i64()?, i["name"].as_str()?)))))
}

pub fn fetch_meta(id: i64, force: bool) -> Result<()> {
    let Some(g) = library::get_game(id)? else { return Ok(()) };
    // Resultados vazios são tentados de novo após 1 dia; os válidos, após 14.
    let ttl = if g.meta_is_none() { DAY } else { 14 * DAY };
    if !force && g.meta_fetched_at().is_some_and(|t| now() - t < ttl) || g.is_minecraft() {
        return Ok(());
    }
    let none = |by: &str| library::set_meta(id, &json!({ "source": "none", "matchedBy": by, "fetchedAt": now() }));
    let (appid, by) = match g.steam_app_id {
        Some(a) => (a, if g.platform == "steam" { "appid" } else { "manual" }),
        None => match steam_id_by_name(&g.name)? {
            Some(a) => {
                db::run("UPDATE games SET steam_app_id = ? WHERE id = ?", [a, id])?;
                (a, "name")
            }
            None => return none("name"),
        },
    };
    let Some(d) = steam_details(appid, &settings::get().language)? else { return none(by) };

    let extra = library::extra(id);
    let installed: Vec<&str> = extra.get("installedDlcIds").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
    let dlc_ids: Vec<i64> = d["dlc"].as_array().into_iter().flatten().filter_map(Value::as_i64).take(60).collect();
    let names = dlc_names(&dlc_ids);
    let dlcs: Vec<Value> = names.iter().map(|(i, n)| json!({ "id": i, "name": n, "installed": installed.contains(&i.to_string().as_str()) })).collect();

    let list = |v: &Value, k: &str| -> Vec<Value> { v.as_array().into_iter().flatten().map(|x| if k.is_empty() { x.clone() } else { x[k].clone() }).collect() };
    let mut m = json!({
        "source": "Steam Store", "matchedBy": by, "fetchedAt": now(), "dlcIds": dlc_ids, "dlcs": dlcs,
        "developers": list(&d["developers"], ""), "publishers": list(&d["publishers"], ""),
        "genres": list(&d["genres"], "description"),
        "screenshots": list(&d["screenshots"], "path_full").into_iter().take(12).collect::<Vec<_>>(),
    });
    let mut put = |k: &str, v: Value| {
        if !v.is_null() && v != "" {
            m[k] = v;
        }
    };
    put("description", json!(html_to_text(&d["short_description"])));
    put("about", json!(html_to_text(&d["about_the_game"])));
    put("releaseDate", d["release_date"]["date"].clone());
    put("recommendations", d["recommendations"]["total"].clone());
    put("website", d["website"].clone());
    if d["metacritic"]["score"].is_number() {
        put("metacritic", json!({ "score": d["metacritic"]["score"], "url": d["metacritic"]["url"] }));
    }
    if d["pc_requirements"].is_object() {
        let r = &d["pc_requirements"];
        put("requirements", json!({ "minimum": html_to_text(&r["minimum"]), "recommended": html_to_text(&r["recommended"]) }));
    }
    library::set_meta(id, &m)?;
    events::updated(id);
    Ok(())
}

/// Nomes das DLCs em uma única consulta (a versão 1 fazia uma por DLC, com pausa entre elas).
fn dlc_names(ids: &[i64]) -> Vec<(i64, String)> {
    if ids.is_empty() {
        return vec![];
    }
    match store_items(ids) {
        Ok(items) => ids
            .iter()
            .filter_map(|i| {
                let it = items.iter().find(|x| x["id"].as_i64() == Some(*i) && x["success"] == 1)?;
                Some((*i, it["name"].as_str()?.trim().to_string()))
            })
            .collect(),
        Err(e) => {
            crate::warning!("meta", "Nomes de DLC: {e}");
            vec![]
        }
    }
}

/// Dados públicos da loja para até 50 itens por chamada.
pub fn store_items(ids: &[i64]) -> Result<Vec<Value>> {
    let mut out = vec![];
    for b in ids.chunks(50) {
        let input = json!({
            "ids": b.iter().map(|i| json!({ "appid": i })).collect::<Vec<_>>(),
            "context": { "language": "brazilian", "country_code": "BR" },
            "data_request": { "include_assets": true }
        });
        let url = format!("https://api.steampowered.com/IStoreBrowseService/GetItems/v1?input_json={}", urlencoding::encode(&input.to_string()));
        if let Value::Array(a) = net::json(&url)?["response"]["store_items"].take() {
            out.extend(a);
        }
    }
    Ok(out)
}

fn steam_art(appid: i64, kind: &str) -> Vec<String> {
    let files: &[&str] = match kind {
        "cover" => &["library_600x900_2x.jpg", "library_600x900.jpg"],
        "hero" => &["library_hero.jpg"],
        "logo" => &["logo.png"],
        _ => &[],
    };
    files
        .iter()
        .flat_map(|f| {
            [
                format!("https://shared.cloudflare.steamstatic.com/store_item_assets/steam/apps/{appid}/{f}"),
                format!("https://cdn.cloudflare.steamstatic.com/steam/apps/{appid}/{f}"),
            ]
        })
        .collect()
}

/// Procura cada arte em ordem: disco da plataforma, endereço informado por ela, Steam, SteamGridDB.
pub fn fetch_art(id: i64, local: &ImageSet, remote: &ImageSet) -> Result<()> {
    let Some(g) = library::get_game(id)? else { return Ok(()) };
    let mut changed = false;
    for kind in ["cover", "hero", "logo", "icon"] {
        if !images::has(id, kind) {
            changed |= find_art(&g, kind, local, remote);
        }
    }
    if changed {
        events::updated(id);
    }
    Ok(())
}

fn find_art(g: &Game, kind: &str, local: &ImageSet, remote: &ImageSet) -> bool {
    if local.get(kind).is_some_and(|p| images::save_from_file(g.id, kind, Path::new(p), &g.platform, false).is_ok()) {
        return true;
    }
    if remote.get(kind).is_some_and(|u| images::save_from_url(g.id, kind, u, &g.platform).is_ok()) {
        return true;
    }
    if let Some(a) = g.steam_app_id
        && steam_art(a, kind).iter().any(|u| images::save_from_url(g.id, kind, u, "steam").is_ok()) {
            return true;
        }
    if settings::get().steam_grid_db_key.is_empty() {
        return false;
    }
    sgdb_game(g)
        .and_then(|s| sgdb::best_image(s.id, kind))
        .is_some_and(|u| images::save_from_url(g.id, kind, &u, "steamgriddb-auto").is_ok())
}

/// Jogo correspondente no SteamGridDB.
pub fn sgdb_game(g: &Game) -> Option<sgdb::Match> {
    g.steam_app_id
        .and_then(sgdb::by_steam_id)
        .or_else(|| sgdb::search(if g.is_minecraft() { "Minecraft" } else { &g.name }).ok()?.into_iter().next())
}

// ---------------- Fila em segundo plano ----------------

struct Job {
    id: i64,
    local: ImageSet,
    remote: ImageSet,
}

static QUEUE: Mutex<VecDeque<Job>> = Mutex::new(VecDeque::new());
static WAKE: Condvar = Condvar::new();
static START: Once = Once::new();

pub fn enqueue(id: i64, local: ImageSet, remote: ImageSet) {
    {
        let mut q = QUEUE.lock();
        if !q.iter().any(|j| j.id == id) {
            q.push_back(Job { id, local, remote });
        }
    }
    START.call_once(|| {
        // Duas threads: baixa em paralelo sem pressionar os servidores.
        for _ in 0..2 {
            std::thread::spawn(worker);
        }
    });
    WAKE.notify_one();
}

pub fn enqueue_missing() -> Result<()> {
    for g in library::list_games()? {
        let stale = g.meta_is_none() && g.meta_fetched_at().is_some_and(|t| now() - t > DAY);
        if g.installed && (!g.images.contains_key("cover") || !g.images.contains_key("hero") || g.meta.is_none() || stale) {
            enqueue(g.id, ImageSet::default(), ImageSet::default());
        }
    }
    Ok(())
}

fn worker() {
    loop {
        let job = {
            let mut q = QUEUE.lock();
            while q.is_empty() {
                WAKE.wait(&mut q);
            }
            q.pop_front().unwrap()
        };
        let s = settings::get();
        let step = || -> Result<()> {
            // Metadados primeiro: identificam o AppID usado para buscar artes. Jogos da conta
            // recebem só a arte aqui; a descrição é buscada ao abrir a página deles.
            if s.auto_fetch_meta && library::get_game(job.id)?.is_some_and(|g| g.installed)
                && let Err(e) = fetch_meta(job.id, false) {
                    crate::warning!("meta", "Dados do jogo {}: {e}", job.id);
                }
            if s.auto_fetch_art {
                fetch_art(job.id, &job.local, &job.remote)?;
            }
            Ok(())
        };
        if let Err(e) = step() {
            crate::warning!("meta", "Artes do jogo {}: {e}", job.id);
        }
        nap(120);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_becomes_plain_text() {
        let t = html_to_text(&json!("<h1>A</h1><ul><li>um &amp; dois<li>x</ul><script>b</script><br><br><br><br>fim")).unwrap();
        assert!(!t.contains('<') && t.contains("• um & dois") && !t.contains("\n\n\n"), "{t}");
    }

    #[test]
    fn short_names_need_exact_match() {
        let items = [(1, "Rust Legacy"), (2, "Tom Clancy's The Division")];
        assert_eq!(match_name("Rust", items.into_iter()), None);
        assert_eq!(match_name("The Division", items.into_iter()), Some(2));
        assert_eq!(match_name("RUST™ legacy", items.into_iter()), Some(1));
    }
}
