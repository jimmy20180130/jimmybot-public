use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::literals::s;

use crate::logger;
use crate::windows_api::json::{parse_json, Json};
use crate::windows_api::strbuf::StrBuf;
use crate::windows_api::time_fmt::{format_uuid_simple, now_unix_secs, parse_uuid};
use crate::windows_api::win32;
use crate::windows_api::winhttp::{request, url_encode_form};

// Macros, not consts: s! has to sit where the string is used, so it is decoded there
macro_rules! msa_client_id {
    () => {
        s!("00000000441cc96b")
    };
}
macro_rules! msa_scope {
    () => {
        s!("service::user.auth.xboxlive.com::MBI_SSL")
    };
}

static CACHE_LOCK: win32::Mutex<()> = win32::Mutex::new(());

#[derive(Debug, Clone)]
pub struct MinecraftAccount {
    pub username: String,
    pub uuid: [u8; 16],
    pub access_token: String,
}

fn cache_path() -> String {
    if let Some(appdata) = win32::get_env(s!("APPDATA")) {
        let mut mc_dir = StrBuf::new();
        mc_dir.push_str(&appdata).push_str(s!("\\.minecraft"));
        if win32::path_exists(&mc_dir.s) {
            mc_dir.push_str(s!("\\azalea-auth.json"));
            return mc_dir.into_string();
        }
    }
    String::from(s!("auth_cache.json"))
}

fn load_cache() -> Vec<Json> {
    let path = cache_path();
    let Ok(raw) = win32::read_file_to_string(&path) else {
        return Vec::new();
    };
    match parse_json(&raw) {
        Ok(Json::Arr(a)) => a,
        _ => Vec::new(),
    }
}

fn save_cache_entry(cache_key: &str, entry: Json) {
    let _g = CACHE_LOCK.lock();
    let mut all = load_cache();
    if let Some(pos) = find_cache_entry(&all, cache_key) {
        all[pos] = entry;
    } else {
        all.push(entry);
    }
    let path = cache_path();
    let s = Json::Arr(all).to_json_string();
    let _ = win32::write_file_bytes(&path, s.as_bytes());
}

fn find_cache_entry(all: &[Json], cache_key: &str) -> Option<usize> {
    all.iter().position(|e| {
        e.get("email")
            .and_then(Json::as_str)
            .is_some_and(|s| s.eq_ignore_ascii_case(cache_key))
            || e.get("profile")
                .and_then(|p| p.get("name"))
                .and_then(Json::as_str)
                .is_some_and(|s| s.eq_ignore_ascii_case(cache_key))
    })
}

fn extract_account_from_cache(entry: &Json) -> Option<(MinecraftAccount, u64, String)> {
    let mca = entry.get("mca")?;
    let exp = mca.get("expires_at")?.as_u64()?;
    let token = String::from(mca.get("data")?.get("access_token")?.as_str()?);
    let prof = entry.get("profile")?;
    let name = String::from(prof.get("name")?.as_str()?);
    let uuid = parse_uuid(prof.get("id")?.as_str()?).ok()?;
    let refresh = String::from(
        entry
            .get("msa")?
            .get("data")?
            .get("refresh_token")?
            .as_str()?,
    );
    Some((
        MinecraftAccount {
            username: name,
            uuid,
            access_token: token,
        },
        exp,
        refresh,
    ))
}

pub fn authenticate_microsoft(cache_key: &str) -> Result<MinecraftAccount, String> {
    let cached = {
        let _g = CACHE_LOCK.lock();
        let all = load_cache();
        find_cache_entry(&all, cache_key).and_then(|pos| extract_account_from_cache(&all[pos]))
    };

    if let Some((acct, exp, refresh_token)) = cached {
        if exp > now_unix_secs().saturating_add(300) {
            return Ok(acct);
        }
        let mut b = StrBuf::new();
        b.push_str(s!("[Auth:"))
            .push_str(cache_key)
            .push_str(s!("] 正在更新 Microsoft 登入憑證..."));
        logger::info(&b.s);
        if let Ok(msa) = refresh_msa_token(&refresh_token) {
            if let Ok((entry, updated)) = finish_login_chain(cache_key, msa) {
                save_cache_entry(cache_key, entry);
                return Ok(updated);
            }
        }
    }

    let msa = device_code_login(cache_key)?;
    let (entry, acct) = finish_login_chain(cache_key, msa)?;
    save_cache_entry(cache_key, entry);
    Ok(acct)
}

fn post_form_json(url: &str, pairs: &[(&str, &str)]) -> Result<(u32, Json), String> {
    post(
        url,
        &[("Content-Type", "application/x-www-form-urlencoded")],
        &url_encode_form(pairs),
    )
}

fn post_json(url: &str, payload: &Json) -> Result<(u32, Json), String> {
    post(
        url,
        &[
            ("Content-Type", "application/json"),
            ("Accept", "application/json"),
        ],
        payload.to_json_string().as_bytes(),
    )
}

/// An empty body reads as Null: sessionserver's join answers 204 with no body
fn post(url: &str, headers: &[(&str, &str)], body: &[u8]) -> Result<(u32, Json), String> {
    let resp = request("POST", url, headers, Some(body))?;
    let text = resp.text();
    let j = if text.trim().is_empty() {
        Json::Null
    } else {
        parse_json(&text)?
    };
    Ok((resp.status, j))
}

/// The string at `key`, or an error naming the field Microsoft or Mojang left out
fn str_field<'a>(j: &'a Json, key: &str) -> Result<&'a str, String> {
    j.get(key).and_then(Json::as_str).ok_or_else(|| {
        let mut b = StrBuf::new();
        b.push_str(s!("登入回應缺少欄位: ")).push_str(key);
        b.into_string()
    })
}

fn device_code_login(cache_key: &str) -> Result<(u64, Json), String> {
    let (st, j) = post_form_json(
        s!("https://login.live.com/oauth20_connect.srf"),
        &[
            ("client_id", msa_client_id!()),
            ("scope", msa_scope!()),
            ("response_type", "device_code"),
        ],
    )?;
    if !(200..300).contains(&st) {
        return Err(String::from(s!("裝置碼申請失敗")));
    }

    let user_code = str_field(&j, "user_code")?;
    let device_code = String::from(str_field(&j, "device_code")?);
    let default_uri = s!("https://www.microsoft.com/link");
    let uri = j
        .get("verification_uri")
        .and_then(Json::as_str)
        .unwrap_or(default_uri);
    let (interval_ms, expires_in) = clamp_device_poll_params(
        j.get("interval").and_then(Json::as_u64),
        j.get("expires_in").and_then(Json::as_u64),
    );

    let mut b = StrBuf::new();
    b.push_str(s!("[Auth:"))
        .push_str(cache_key)
        .push_str(s!("] 請開啟 "))
        .push_str(uri)
        .push_str(s!(" 並輸入驗證碼: "))
        .push_str(user_code);
    logger::warn(&b.s);

    let deadline = now_unix_secs().saturating_add(expires_in);
    loop {
        if now_unix_secs() >= deadline {
            return Err(String::from(s!("Microsoft 裝置驗證碼已逾時")));
        }
        win32::sleep_ms(interval_ms);

        let (st, body) = post_form_json(
            s!("https://login.live.com/oauth20_token.srf"),
            &[
                (
                    "grant_type",
                    s!("urn:ietf:params:oauth:grant-type:device_code"),
                ),
                ("client_id", msa_client_id!()),
                ("device_code", &device_code),
            ],
        )?;
        if (200..300).contains(&st) {
            let exp = now_unix_secs().saturating_add(
                body.get("expires_in")
                    .and_then(Json::as_u64)
                    .unwrap_or(3600),
            );
            return Ok((exp, body));
        }
        match body.get("error").and_then(Json::as_str).unwrap_or("") {
            "authorization_pending" => continue,
            "slow_down" => {
                win32::sleep_ms(5000);
                continue;
            }
            _ => return Err(String::from(s!("Microsoft 登入失敗"))),
        }
    }
}

fn refresh_msa_token(refresh_token: &str) -> Result<(u64, Json), String> {
    let (st, body) = post_form_json(
        s!("https://login.live.com/oauth20_token.srf"),
        &[
            ("client_id", msa_client_id!()),
            ("refresh_token", refresh_token),
            ("grant_type", "refresh_token"),
            ("scope", msa_scope!()),
        ],
    )?;
    if !(200..300).contains(&st) {
        return Err(String::from(s!("更新 Microsoft 登入憑證失敗")));
    }
    let exp = now_unix_secs().saturating_add(
        body.get("expires_in")
            .and_then(Json::as_u64)
            .unwrap_or(3600),
    );
    Ok((exp, body))
}

fn finish_login_chain(
    cache_key: &str,
    msa: (u64, Json),
) -> Result<(Json, MinecraftAccount), String> {
    let msa_token = str_field(&msa.1, "access_token")?;

    let mut rps = StrBuf::new();
    rps.push_str("d=").push_str(msa_token);

    let xbl_req = Json::obj(vec![
        (
            "Properties",
            Json::obj(vec![
                ("AuthMethod", Json::Str(String::from("RPS"))),
                (
                    "SiteName",
                    Json::Str(String::from(s!("user.auth.xboxlive.com"))),
                ),
                ("RpsTicket", Json::Str(rps.into_string())),
            ]),
        ),
        (
            "RelyingParty",
            Json::Str(String::from(s!("http://auth.xboxlive.com"))),
        ),
        ("TokenType", Json::Str(String::from("JWT"))),
    ]);
    let (st, xbl) = post_json(
        s!("https://user.auth.xboxlive.com/user/authenticate"),
        &xbl_req,
    )?;
    if !(200..300).contains(&st) {
        return Err(String::from(s!("Xbox Live 驗證失敗")));
    }
    let xbl_token = String::from(str_field(&xbl, "Token")?);
    let xui = xbl
        .get("DisplayClaims")
        .and_then(|d| d.get("xui"))
        .and_then(Json::as_arr)
        .and_then(|a| a.first())
        .unwrap_or(&Json::Null);
    let uhs = String::from(str_field(xui, "uhs")?);

    let xsts_req = Json::obj(vec![
        (
            "Properties",
            Json::obj(vec![
                ("SandboxId", Json::Str(String::from("RETAIL"))),
                ("UserTokens", Json::Arr(vec![Json::Str(xbl_token)])),
            ]),
        ),
        (
            "RelyingParty",
            Json::Str(String::from(s!("rp://api.minecraftservices.com/"))),
        ),
        ("TokenType", Json::Str(String::from("JWT"))),
    ]);
    let (st, xsts) = post_json(
        s!("https://xsts.auth.xboxlive.com/xsts/authorize"),
        &xsts_req,
    )?;
    if !(200..300).contains(&st) {
        return Err(String::from(s!("XSTS 授權失敗")));
    }
    let xsts_token = str_field(&xsts, "Token")?;

    let mut id_tok = StrBuf::new();
    id_tok
        .push_str("XBL3.0 x=")
        .push_str(&uhs)
        .push_ch(';')
        .push_str(xsts_token);
    let mc_req = Json::obj(vec![("identityToken", Json::Str(id_tok.into_string()))]);
    let (st, mca) = post_json(
        s!("https://api.minecraftservices.com/authentication/login_with_xbox"),
        &mc_req,
    )?;
    if !(200..300).contains(&st) {
        return Err(String::from(s!("Minecraft 登入失敗")));
    }
    let mc_token = String::from(str_field(&mca, "access_token")?);
    let mca_exp = now_unix_secs().saturating_add(
        mca.get("expires_in")
            .and_then(Json::as_u64)
            .unwrap_or(86400),
    );

    let mut bearer = StrBuf::new();
    bearer.push_str("Bearer ").push_str(&mc_token);
    let resp = request(
        "GET",
        s!("https://api.minecraftservices.com/minecraft/profile"),
        &[("Authorization", &bearer.s)],
        None,
    )?;
    if !(200..300).contains(&resp.status) {
        return Err(String::from(s!("無法取得 Minecraft Java 版的玩家資料")));
    }
    let prof = parse_json(&resp.text())?;
    let uuid = parse_uuid(str_field(&prof, "id")?)?;
    let name = String::from(str_field(&prof, "name")?);

    let cache_entry = Json::obj(vec![
        ("email", Json::Str(String::from(cache_key))),
        (
            "msa",
            Json::obj(vec![
                ("expires_at", Json::Num(msa.0 as f64)),
                ("data", msa.1),
            ]),
        ),
        (
            "xbl",
            Json::obj(vec![
                ("expires_at", Json::Num((now_unix_secs() + 86400) as f64)),
                ("data", xbl),
            ]),
        ),
        (
            "mca",
            Json::obj(vec![
                ("expires_at", Json::Num(mca_exp as f64)),
                ("data", mca),
            ]),
        ),
        ("profile", prof),
    ]);

    Ok((
        cache_entry,
        MinecraftAccount {
            username: name,
            uuid,
            access_token: mc_token,
        },
    ))
}

pub fn join_session_server(account: &MinecraftAccount, server_hash: &str) -> Result<(), String> {
    let payload = Json::obj(vec![
        ("accessToken", Json::Str(account.access_token.clone())),
        (
            "selectedProfile",
            Json::Str(format_uuid_simple(&account.uuid)),
        ),
        ("serverId", Json::Str(String::from(server_hash))),
    ]);
    let (st, _) = post_json(
        s!("https://sessionserver.mojang.com/session/minecraft/join"),
        &payload,
    )?;
    if !(200..300).contains(&st) {
        return Err(String::from(s!("Mojang sessionserver 驗證失敗")));
    }
    Ok(())
}

fn clamp_device_poll_params(interval: Option<u64>, expires_in: Option<u64>) -> (u32, u64) {
    let interval_secs = interval.unwrap_or(5).clamp(5, 60);
    let expires = expires_in.unwrap_or(900).clamp(1, 3600);
    ((interval_secs * 1000) as u32, expires)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_clamp_device_poll_params_bounds() {
        assert_eq!(clamp_device_poll_params(None, None), (5_000, 900));
        assert_eq!(clamp_device_poll_params(Some(1), Some(0)), (5_000, 1));
        assert_eq!(
            clamp_device_poll_params(Some(4_294_968), Some(u64::MAX)),
            (60_000, 3600)
        );
    }
}
