//! `shared/lockfile.ts` and `shared/region.ts`: what the Riot Client and Valorant leave on this PC.

use serde_json::Value;

/// No `Debug`: the password opens the Riot Client's local API.
#[derive(Clone, PartialEq, Eq)]
pub struct Lockfile {
    pub pid: u32,
    pub port: u16,
    pub password: String,
    pub https: bool,
}

/// "name:pid:port:password:protocol", read from the right so a name with ':' still works.
pub fn parse_lockfile(raw: &str) -> Option<Lockfile> {
    let mut parts = raw.trim().rsplitn(5, ':');
    let https = match parts.next()?.trim().to_lowercase().as_str() {
        "https" => true,
        "http" => false,
        _ => return None,
    };
    let password = parts.next().filter(|p| !p.is_empty())?.to_owned();
    let port = parts.next()?.trim().parse().ok().filter(|p| *p > 0)?;
    let pid = parts.next()?.trim().parse().ok()?;
    parts.next()?;
    Some(Lockfile { pid, port, password, https })
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionInfo {
    pub region: Option<String>,
    pub shard: Option<String>,
    pub version: Option<String>,
}

fn alnum(s: &str) -> String {
    s.chars().take_while(char::is_ascii_alphanumeric).collect::<String>().to_lowercase()
}

/// Valorant's entry in `/product-session/v1/external-sessions`: `None` when the game isn't running.
pub fn parse_valorant_session(json: &Value) -> Option<SessionInfo> {
    let game = json.as_object()?.values().find(|s| s["productId"].as_str().is_some_and(|p| p.eq_ignore_ascii_case("valorant")))?;
    let mut info = SessionInfo { version: game["version"].as_str().filter(|v| !v.is_empty()).map(str::to_owned), ..Default::default() };
    for arg in game["launchConfiguration"]["arguments"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        let arg = arg.to_lowercase();
        if let Some(r) = arg.strip_prefix("-ares-deployment=") {
            info.region = Some(alnum(r)).filter(|r| !r.is_empty());
        } else if let Some(host) = arg.strip_prefix("-config-endpoint=").and_then(|u| u.split_once("://shared.")).map(|(_, h)| h) {
            let shard = alnum(host);
            info.shard = host[shard.len()..].starts_with(".a.pvp.net").then_some(shard);
        }
    }
    Some(info)
}

/// ShooterGame.log: the last version and glz host it mentions.
pub fn parse_shooter_log(text: &str) -> SessionInfo {
    let after = |marker: &str| text.rfind(marker).map(|i| &text[i + marker.len()..]);
    let version = after("CI server version:").and_then(|t| t.split_whitespace().next()).map(str::to_owned);
    let glz = text.rmatch_indices("https://glz-").find_map(|(i, m)| {
        let rest = &text[i + m.len()..];
        let region = alnum(rest);
        let rest = rest[region.len()..].strip_prefix("-1.")?;
        let shard = alnum(rest);
        rest[shard.len()..].starts_with(".a.pvp.net").then_some((region, shard))
    });
    SessionInfo { region: glz.as_ref().map(|g| g.0.clone()), shard: glz.map(|g| g.1), version }
}

/// `tests/lockfile.test.ts`, `tests/region.test.ts`
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_a_lockfile_from_the_right() {
        let l = parse_lockfile("Riot Client:1234:51000:s3cret:https\n").unwrap();
        assert!((l.pid, l.port, l.https) == (1234, 51000, true) && l.password == "s3cret");
        assert!(parse_lockfile("Riot:Client:1:2:p:http").is_some_and(|l| l.port == 2 && !l.https));
        for bad in ["", "a:b", "Riot Client:1:0:p:https", "Riot Client:1:99999:p:https", "Riot Client:x:1:p:https", "Riot Client:1:2::https", "Riot Client:1:2:p:ftp"] {
            assert!(parse_lockfile(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn reads_region_shard_and_version_from_the_running_game() {
        let s = json!({ "host_app": { "productId": "riot_client" }, "x": { "productId": "valorant", "version": "release-1.2", "launchConfiguration": { "arguments": ["-ares-deployment=latam", "-config-endpoint=https://shared.na.a.pvp.net", "-subject=x"] } } });
        assert_eq!(parse_valorant_session(&s), Some(SessionInfo { region: Some("latam".into()), shard: Some("na".into()), version: Some("release-1.2".into()) }));
        assert_eq!(parse_valorant_session(&json!({ "host_app": { "productId": "riot_client" } })), None);
        assert_eq!(parse_valorant_session(&Value::Null), None);
    }

    #[test]
    fn takes_the_last_markers_in_the_game_log() {
        let log = "CI server version: release-1.0\nhttps://glz-eu-1.eu.a.pvp.net/x\nCI server version: release-2.0 z\n https://glz-ap-1.ap.a.pvp.net/session https://glz-broken";
        assert_eq!(parse_shooter_log(log), SessionInfo { region: Some("ap".into()), shard: Some("ap".into()), version: Some("release-2.0".into()) });
        assert_eq!(parse_shooter_log("nothing"), SessionInfo::default());
    }
}
