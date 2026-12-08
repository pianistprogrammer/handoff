use relay_lib::model::*;
use relay_lib::paths::Paths;
use relay_lib::providers::{self, claude, codex, pi};
use relay_lib::{launch, util};

fn sample() -> Vec<Turn> {
    vec![
        Turn { role: "user".into(), text: "Remember PINEAPPLE-42 — ünïcode \"quotes\" 'single'\nsecond line".into() },
        Turn { role: "assistant".into(), text: "OK.\n\n```rust\nfn main() {}\n```".into() },
        Turn { role: "user".into(), text: "And 7731.".into() },
        Turn { role: "assistant".into(), text: "Got it.".into() },
    ]
}

fn workdir(root: &std::path::Path) -> String {
    let d = root.join("my work 'dir'");
    std::fs::create_dir_all(&d).unwrap();
    d.to_string_lossy().to_string()
}

#[test]
fn claude_roundtrip() {
    let tmp = tempfile::tempdir().unwrap();
    let p = Paths::under(tmp.path());
    let cwd = workdir(tmp.path());
    let s = claude::write(&p, &cwd, &sample()).unwrap();
    assert_eq!(s.harness, Harness::Claude);
    assert!(s.file.contains(&util::claude_project_dir(&cwd)));
    assert_eq!(claude::transcript(&s.file).unwrap(), sample());
    let found = claude::discover(&p);
    assert_eq!(found.len(), 1);
    let parsed = claude::parse(&found[0]).unwrap();
    assert_eq!(parsed.id, s.id);
    assert_eq!(parsed.launch_cwd, cwd, "launch cwd must be the dir whose slug names the project folder");
    assert!(parsed.title.starts_with("Remember PINEAPPLE-42"));
}

#[test]
fn codex_roundtrip() {
    let tmp = tempfile::tempdir().unwrap();
    let p = Paths::under(tmp.path());
    let cwd = workdir(tmp.path());
    let s = codex::write(&p, &cwd, &sample()).unwrap();
    assert_eq!(codex::transcript(&s.file).unwrap(), sample());
    let found = codex::discover(&p);
    assert_eq!(found.len(), 1);
    let parsed = codex::parse(&found[0]).unwrap();
    assert_eq!(parsed.id, s.id);
    assert_eq!(parsed.cwd, cwd);
}

#[test]
fn pi_roundtrip_and_subagents_hidden() {
    let tmp = tempfile::tempdir().unwrap();
    let p = Paths::under(tmp.path());
    let cwd = workdir(tmp.path());
    let s = pi::write(&p, &cwd, &sample()).unwrap();
    assert_eq!(pi::transcript(&s.file).unwrap(), sample());
    let parsed = pi::parse(std::path::Path::new(&s.file)).unwrap();
    assert_eq!(parsed.id, s.id);

    // A sub-agent run (header has parentSession) must not be listed.
    let sub = std::path::Path::new(&s.file).with_file_name("sub.jsonl");
    let content = std::fs::read_to_string(&s.file).unwrap();
    let mut lines: Vec<String> = content.lines().map(String::from).collect();
    let mut hdr: serde_json::Value = serde_json::from_str(&lines[0]).unwrap();
    hdr["parentSession"] = serde_json::json!("/some/parent.jsonl");
    lines[0] = hdr.to_string();
    std::fs::write(&sub, lines.join("\n")).unwrap();
    assert!(pi::parse(&sub).is_none());
}

#[test]
fn pi_follows_active_branch_only() {
    let tmp = tempfile::tempdir().unwrap();
    let f = tmp.path().join("t.jsonl");
    let m = |id: &str, parent: Option<&str>, role: &str, text: &str| {
        serde_json::json!({"type":"message","id":id,"parentId":parent,"message":{"role":role,"content":text}}).to_string()
    };
    let lines = vec![
        serde_json::json!({"type":"session","version":3,"id":"s","cwd":"/x"}).to_string(),
        m("a", None, "user", "root question"),
        m("b", Some("a"), "assistant", "abandoned answer"),
        m("c", Some("a"), "assistant", "kept answer"),
        m("d", Some("c"), "user", "follow up"),
    ];
    std::fs::write(&f, lines.join("\n")).unwrap();
    let t = pi::transcript(f.to_str().unwrap()).unwrap();
    let texts: Vec<_> = t.iter().map(|x| x.text.as_str()).collect();
    assert_eq!(texts, ["root question", "kept answer", "follow up"]);
}

#[test]
fn cross_harness_chain_preserves_conversation() {
    let tmp = tempfile::tempdir().unwrap();
    let p = Paths::under(tmp.path());
    let cwd = workdir(tmp.path());
    let a = claude::write(&p, &cwd, &sample()).unwrap();
    let t1 = claude::transcript(&a.file).unwrap();
    let b = codex::write(&p, &cwd, &t1).unwrap();
    let t2 = codex::transcript(&b.file).unwrap();
    let c = pi::write(&p, &cwd, &t2).unwrap();
    let t3 = pi::transcript(&c.file).unwrap();
    assert_eq!(t3, sample());
}

#[test]
fn normalize_merges_roles_and_drops_leading_assistant() {
    let t = vec![
        Turn { role: "assistant".into(), text: "stray".into() },
        Turn { role: "user".into(), text: "a".into() },
        Turn { role: "assistant".into(), text: "b".into() },
        Turn { role: "assistant".into(), text: "c".into() },
        Turn { role: "user".into(), text: "d".into() },
    ];
    let n = providers::normalize(t);
    assert_eq!(n.len(), 3);
    assert_eq!(n[0].role, "user");
    assert_eq!(n[1].text, "b\n\nc");
}

#[test]
fn text_helpers() {
    assert_eq!(util::claude_project_dir("/Users/a b/x.y"), "-Users-a-b-x-y");
    assert_eq!(util::claude_project_dir("(unknown cwd)"), "-unknown-cwd");
    assert_eq!(util::clean_text("\u{1b}[31mred\u{1b}[0m\u{7}  text \u{202e}"), "red  text");
    assert!(!util::useful_user_text("<system-reminder>hi"));
    assert!(!util::useful_user_text("# AGENTS.md instructions for /x"));
    assert!(util::useful_user_text("please fix the bug"));
    assert_eq!(util::shell_quote("it's"), "'it'\\''s'");
    assert_eq!(util::uuid_in("rollout-2026-01-01T00-00-00-0198e1a2-1b2c-7d3e-8f40-0123456789ab.jsonl").unwrap(), "0198e1a2-1b2c-7d3e-8f40-0123456789ab");
}

#[test]
fn launch_script_is_safe_for_awkward_paths() {
    let argv = vec!["pi".to_string(), "--session".into(), "/a b/it's.jsonl".into()];
    let s = launch::script_body("/tmp/my dir/o'neil", &argv, "label");
    assert!(s.starts_with("#!/bin/zsh -il\n"));
    assert!(s.contains("cd '/tmp/my dir/o'\\''neil'"));
    assert!(s.contains("'pi' '--session' '/a b/it'\\''s.jsonl'"));
    assert!(s.trim_end().ends_with("exec zsh -l"));
    // sh syntax check of the quoting
    let f = std::env::temp_dir().join("relay-syntax.sh");
    std::fs::write(&f, s.replace("#!/bin/zsh -il", "#!/bin/sh").replace("exec zsh -l", "true")).unwrap();
    let out = std::process::Command::new("/bin/sh").arg("-n").arg(&f).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
}
