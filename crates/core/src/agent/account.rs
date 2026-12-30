//! Read-only provider metadata. Never open a thread or forward credentials to the UI.
use super::{
    Provider,
    process::{Tree, capture, capture_request, drain},
};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

impl Provider {
    pub fn account(self) -> Option<Value> {
        match self {
            Self::Claude => {
                let (ok, text, _) = capture(
                    self.command()?.args(["auth", "status", "--json"]),
                    Duration::from_secs(20),
                )
                .ok()?;
                let data: Value = serde_json::from_str(&text).ok()?;
                if !ok || data["loggedIn"] != true {
                    return None;
                }
                let windows = live_claude_usage()
                    .or_else(|| cached_claude_usage(&data))
                    .unwrap_or_default();
                Some(
                    json!({"email":data["email"],"plan":data["subscriptionType"].as_str().or(data["planTier"].as_str()),"windows":windows}),
                )
            }
            Self::Codex => codex(),
        }
    }
}

// The SDK control request has no user turn. Skip Claude Code's transcript
// analysis, disable tools, and never persist a session for a usage check.
fn live_claude_usage() -> Option<Vec<Value>> {
    let request = json!({"type":"control_request","request_id":"usage",
        "request":{"subtype":"get_usage","skip_behaviors":true}});
    let (ok, output, _) = capture_request(
        Provider::Claude.command()?.args([
            "-p",
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--verbose",
            "--no-session-persistence",
            "--setting-sources",
            "",
            "--strict-mcp-config",
            "--disable-slash-commands",
            "--tools",
            "",
        ]),
        Duration::from_secs(20),
        format!("{request}\n").as_bytes(),
    )
    .ok()?;
    if !ok {
        return None;
    }
    usage_reply(&output, jiff::Timestamp::now().as_second() as u64)
}

fn usage_reply(output: &str, now: u64) -> Option<Vec<Value>> {
    output.lines().find_map(|line| {
        let msg = serde_json::from_str::<Value>(line).ok()?;
        let reply = &msg["response"];
        let data = &reply["response"];
        if msg["type"] != "control_response"
            || reply["request_id"] != "usage"
            || reply["subtype"] != "success"
            || data["rate_limits_available"] != true
            || !data["rate_limits"].is_object()
        {
            return None;
        }
        let windows = plan_windows(&data["rate_limits"], now, now, false);
        (!windows.is_empty()).then_some(windows)
    })
}

// Claude Code stores its last subscription snapshot separately from the stream.
// Only deserialize account matching fields and the two public usage windows.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClaudeConfig {
    oauth_account: Identity,
    cached_usage_utilization: Snapshot,
}
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Identity {
    account_uuid: String,
    email_address: String,
    organization_uuid: Option<String>,
}
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Snapshot {
    account_uuid: String,
    fetched_at_ms: u64,
    utilization: Value,
}

fn cached_claude_usage(account: &Value) -> Option<Vec<Value>> {
    let path = match std::env::var_os("CLAUDE_CONFIG_DIR") {
        Some(dir) if !dir.is_empty() => std::path::PathBuf::from(dir).join(".claude.json"),
        _ => dirs::home_dir()?.join(".claude.json"),
    };
    let config: ClaudeConfig = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    config.windows(account, jiff::Timestamp::now().as_second() as u64)
}

impl ClaudeConfig {
    fn windows(self, account: &Value, now: u64) -> Option<Vec<Value>> {
        let identity = self.oauth_account;
        let cache = self.cached_usage_utilization;
        let observed = cache.fetched_at_ms / 1000;
        if identity.account_uuid.is_empty()
            || identity.account_uuid != cache.account_uuid
            || !identity
                .email_address
                .eq_ignore_ascii_case(account["email"].as_str()?)
            || account["orgId"]
                .as_str()
                .is_some_and(|id| Some(id) != identity.organization_uuid.as_deref())
            || observed > now + 60
        {
            return None;
        }
        Some(plan_windows(&cache.utilization, observed, now, true))
    }
}

fn plan_windows(limits: &Value, observed: u64, now: u64, cached: bool) -> Vec<Value> {
    let mut windows = vec![];
    for (key, kind, minutes) in [
        ("five_hour", "session", 300u64),
        ("seven_day", "weekly_all", 10080),
    ] {
        let mut item = &limits[key];
        if item.is_null()
            && let Some(limit) = limits["limits"]
                .as_array()
                .and_then(|list| list.iter().find(|limit| limit["kind"] == kind))
        {
            item = limit;
        }
        // Both the control reply and cache report percentages, unlike stream events.
        let Some(percent) = [
            "utilization_precise",
            "percent_precise",
            "utilization",
            "percent",
        ]
        .iter()
        .find_map(|k| item[*k].as_f64())
        .filter(|n| (0.0..=100.0).contains(n)) else {
            continue;
        };
        let reset = reset_seconds(&item["resets_at"]);
        if reset.map_or(!cached && item["resets_at"].is_null(), |t| {
            t > now && observed + minutes * 60 + 60 >= t
        }) {
            windows.push(json!({"minutes":minutes,"percent":percent,"reset":reset,"observed":observed,"cached":cached,"blocked":item["utilization"].as_f64()==Some(100.)}));
        }
    }
    windows
}

fn reset_seconds(v: &Value) -> Option<u64> {
    if let Some(n) = v.as_u64() {
        return Some(if n > 10_000_000_000 { n / 1000 } else { n });
    }
    v.as_str()?
        .parse::<jiff::Timestamp>()
        .ok()?
        .as_second()
        .try_into()
        .ok()
}

fn codex() -> Option<Value> {
    let tree = Tree::new().ok()?;
    let mut child = tree
        .spawn(Provider::Codex.command()?.arg("app-server"))
        .ok()?;
    let _errors = child.stderr.take().map(drain);
    let result = (|| {
        let mut input = child.stdin.take()?;
        let output = child.stdout.take()?;
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                if let Ok(v) = serde_json::from_str::<Value>(&line)
                    && v.get("id").is_some()
                    && v.get("method").is_none()
                    && tx.send(v).is_err()
                {
                    break;
                }
            }
        });
        let until = Instant::now() + Duration::from_secs(12);
        let mut call = |msg: Value| -> Option<Value> {
            writeln!(input, "{msg}").ok()?;
            input.flush().ok()?;
            if msg.get("id").is_none() {
                return Some(Value::Null);
            }
            loop {
                let v = rx
                    .recv_timeout(until.saturating_duration_since(Instant::now()))
                    .ok()?;
                if v["id"] == msg["id"] {
                    return v.get("result").cloned();
                }
            }
        };
        call(
            json!({"id":1,"method":"initialize","params":{"clientInfo":{"name":"agentix","version":env!("CARGO_PKG_VERSION")}}}),
        )?;
        call(json!({"method":"initialized"}))?;
        let data = call(json!({"id":2,"method":"account/read","params":{"refreshToken":false}}))?;
        let account = &data["account"];
        if account.is_null() {
            return None;
        }
        let reply = call(json!({"id":3,"method":"account/rateLimits/read","params":{}}))
            .unwrap_or_default();
        let limits = &reply["rateLimits"];
        let windows:Vec<_>=["primary","secondary"].iter().filter_map(|key|{
            let v=&limits[*key];
            Some(json!({"minutes":v["windowDurationMins"],"percent":v["usedPercent"].as_f64()?,"reset":v["resetsAt"]}))
        }).collect();
        Some(json!({"email":account["email"],"plan":account["planType"],"windows":windows}))
    })();
    tree.close(&mut child, Duration::from_millis(150));
    result
}

pub(super) fn claude_window(data: &Value) -> Option<Value> {
    let minutes = match data["rateLimitType"]
        .as_str()
        .or(data["rate_limit_type"].as_str())?
    {
        "five_hour" => 300,
        "seven_day" => 10080,
        _ => return None,
    };
    let percent = data["utilization"]
        .as_f64()
        .map(|n| 100. * n)
        .or(data["used_percentage"].as_f64())
        .filter(|n| (0.0..=100.0).contains(n));
    let reset = reset_seconds(&data["resetsAt"]).or_else(|| reset_seconds(&data["resets_at"]));
    Some(
        json!({"minutes":minutes,"percent":percent,"reset":reset,"blocked":data["status"]=="rejected"}),
    )
}

#[test]
fn usage_control_reads_both_plan_windows_without_rescaling() {
    let mut reply = json!({"type":"control_response","response":{"request_id":"usage","subtype":"success",
    "response":{"rate_limits_available":true,"rate_limits":{
        "five_hour":{"utilization":0,"resets_at":null},
        "seven_day":{"utilization":31,"utilization_precise":30.9,"resets_at":"2024-01-02T00:00:00Z"}
    }}}});
    let parse = |v: &Value| usage_reply(&format!("ignored\n{v}\n"), 1704067200);
    let windows = parse(&reply).unwrap();
    assert_eq!(windows.len(), 2);
    assert_eq!(windows[0]["percent"], 0.0);
    assert_eq!(windows[1]["percent"], 30.9);
    assert_eq!(windows[1]["cached"], false);
    reply["response"]["request_id"] = json!("other");
    assert!(parse(&reply).is_none());
    reply["response"]["request_id"] = json!("usage");
    reply["response"]["subtype"] = json!("error");
    assert!(parse(&reply).is_none());
}

#[test]
fn cache_is_account_scoped_and_expires_each_window_independently() {
    let data = json!({
        "oauthAccount":{"accountUuid":"a","emailAddress":"me@example.org","organizationUuid":"org"},
        "cachedUsageUtilization":{"accountUuid":"a","fetchedAtMs":1704067200000_u64,
            "utilization":{
                "five_hour":{"utilization":1,"utilization_precise":0.8,"resets_at":"2024-01-01T04:00:00+01:00"},
                "limits":[{"kind":"weekly_all","percent":24,"resets_at":1704585600000_u64}]
            }}
    });
    let parse = |account, now| {
        serde_json::from_value::<ClaudeConfig>(data.clone())
            .unwrap()
            .windows(&account, now)
    };
    let account = json!({"email":"me@example.org","orgId":"org"});
    let both = parse(account.clone(), 1704067200).unwrap();
    assert_eq!(both[0]["percent"], 0.8);
    assert_eq!(both[0]["reset"], 1704078000);
    let weekly = parse(account, 1704078000).unwrap();
    assert_eq!(weekly.len(), 1);
    assert_eq!(weekly[0]["percent"], 24.0);
    assert!(parse(json!({"email":"other@example.org"}), 1704067200).is_none());
    assert!(
        parse(
            json!({"email":"me@example.org","orgId":"other"}),
            1704067200
        )
        .is_none()
    );
}

#[test]
fn weekly_limit_accepts_percentage_without_scaling_twice() {
    let data = json!({"rate_limit_type":"seven_day","used_percentage":42.5,"resets_at":123});
    let w = claude_window(&data).unwrap();
    assert_eq!(w["minutes"], 10080);
    assert_eq!(w["percent"], 42.5);
    assert_eq!(w["reset"], 123);
}

#[test]
fn distinguishes_missing_usage_from_zero() {
    let mut data = json!({"rateLimitType":"five_hour","resetsAt":42});
    assert!(claude_window(&data).unwrap()["percent"].is_null());
    data["utilization"] = json!(0.25);
    assert_eq!(claude_window(&data).unwrap()["percent"], 25.);
}

#[test]
#[ignore = "reads metadata from connected local CLIs"]
fn connected_accounts() {
    for provider in Provider::ALL {
        let v = provider.account().expect("No connected account");
        if provider == Provider::Claude {
            eprintln!(
                "Live Claude windows: {}",
                v["windows"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|w| w["cached"] == false)
                    .count()
            );
        }
        eprintln!(
            "{} identity={} windows={}",
            provider.name(),
            v["email"].is_string(),
            v["windows"].as_array().map_or(0, Vec::len)
        );
    }
}
