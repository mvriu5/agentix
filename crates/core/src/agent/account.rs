//! Read-only provider metadata. Never open a thread or forward credentials to the UI.
use super::{
    Provider,
    process::{Tree, capture, drain},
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
                    Duration::from_secs(12),
                )
                .ok()?;
                let data: Value = serde_json::from_str(&text).ok()?;
                (ok && data["loggedIn"] == true)
                    .then(|| json!({"email":data["email"],"plan":data["subscriptionType"].as_str().or(data["planTier"].as_str())}))
            }
            Self::Codex => codex(),
        }
    }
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
    let reset = data["resetsAt"].as_u64().or(data["resets_at"].as_u64());
    Some(
        json!({"minutes":minutes,"percent":percent,"reset":reset,"blocked":data["status"]=="rejected"}),
    )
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
        eprintln!(
            "{} identity={} windows={}",
            provider.name(),
            v["email"].is_string(),
            v["windows"].as_array().map_or(0, Vec::len)
        );
    }
}
