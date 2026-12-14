//! Las configuraciones generadas por el servidor (TypeScript) deben leerse sin errores.
use testlock_core::config::{AppsMode, ExamConfig, HostVerdict, Mode};

fn load(name: &str) -> ExamConfig {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn poliformat_fixture() {
    let c = load("config_poliformat.json");
    assert_eq!(c.mode, Mode::Poliformat);
    assert!(c.browser.kiosk);
    assert_eq!(c.apps.mode, AppsMode::Allowlist);
    assert_eq!(c.host_verdict("poliformat.upv.es"), HostVerdict::Allowed);
    assert_eq!(c.host_verdict("chatgpt.com"), HostVerdict::Ai);
    assert_eq!(c.host_verdict("claude.ai"), HostVerdict::AiAllowed); // permitido por el profesor
}

#[test]
fn paper_fixture() {
    let c = load("config_paper.json");
    assert_eq!(c.mode, Mode::Paper);
    assert!(c.files.enforce);
    assert_eq!(c.apps.mode, AppsMode::Denylist);
}
