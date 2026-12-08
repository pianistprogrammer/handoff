use handoff_lib::model::*;
use handoff_lib::paths::Paths;
use handoff_lib::providers::{self, claude, codex, pi};
use handoff_lib::{launch, util};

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
    let f = std::env::temp_dir().join("handoff-syntax.sh");
    std::fs::write(&f, s.replace("#!/bin/zsh -il", "#!/bin/sh").replace("exec zsh -l", "true")).unwrap();
    let out = std::process::Command::new("/bin/sh").arg("-n").arg(&f).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
}

fn ctx_in(root: &std::path::Path) -> providers::Ctx {
    providers::Ctx { paths: Paths::under(root), path_env: "/usr/bin:/bin".into() }
}

fn long_conversation(n_pairs: usize) -> Vec<Turn> {
    let mut v = Vec::new();
    for i in 0..n_pairs {
        v.push(Turn { role: "user".into(), text: format!("question {i}") });
        v.push(Turn { role: "assistant".into(), text: format!("answer {i}") });
    }
    v
}

#[test]
fn hand_off_last_n_keeps_recent_messages_starting_on_a_user_turn() {
    let tmp = tempfile::tempdir().unwrap();
    let ctx = ctx_in(tmp.path());
    let cwd = workdir(tmp.path());
    let src = claude::write(&ctx.paths, &cwd, &long_conversation(10)).unwrap(); // 20 messages

    let all = providers::hand_off(&ctx, &src, Harness::Codex, None).unwrap();
    assert_eq!(all.turns, 20);

    // last 6 messages = q7 a7 q8 a8 q9 a9
    let six = providers::hand_off(&ctx, &src, Harness::Codex, Some(6)).unwrap();
    let t = codex::transcript(&six.session.file).unwrap();
    assert_eq!(t.len(), 6);
    assert_eq!(t[0], Turn { role: "user".into(), text: "question 7".into() });
    assert_eq!(t.last().unwrap().text, "answer 9");

    // an odd cut lands on an assistant turn, which is dropped so the chat opens with the user
    let five = providers::hand_off(&ctx, &src, Harness::Codex, Some(5)).unwrap();
    let t = codex::transcript(&five.session.file).unwrap();
    assert_eq!(t.len(), 4);
    assert_eq!(t[0].role, "user");

    // N larger than the conversation means everything
    let big = providers::hand_off(&ctx, &src, Harness::Pi, Some(500)).unwrap();
    assert_eq!(big.turns, 20);

    // same-harness resume never converts, whatever N is
    let same = providers::hand_off(&ctx, &src, Harness::Claude, Some(2)).unwrap();
    assert!(!same.converted);
    assert_eq!(same.session.id, src.id);
}

#[test]
fn delete_removes_only_the_selected_session() {
    let tmp = tempfile::tempdir().unwrap();
    let ctx = ctx_in(tmp.path());
    let cwd = workdir(tmp.path());
    let a = claude::write(&ctx.paths, &cwd, &long_conversation(2)).unwrap();
    let b = claude::write(&ctx.paths, &cwd, &long_conversation(3)).unwrap();
    // companion folder named after the session id (tool results etc.)
    let companion = std::path::Path::new(&a.file).with_extension("");
    std::fs::create_dir_all(companion.join("tool-results")).unwrap();

    providers::delete(&ctx, &a).unwrap();
    assert!(!std::path::Path::new(&a.file).exists());
    assert!(!companion.exists());
    assert!(std::path::Path::new(&b.file).exists(), "other sessions must survive");

    let p = pi::write(&ctx.paths, &cwd, &long_conversation(1)).unwrap();
    providers::delete(&ctx, &p).unwrap();
    assert!(!std::path::Path::new(&p.file).exists());
}

#[test]
fn delete_refuses_paths_outside_the_harness_store() {
    let tmp = tempfile::tempdir().unwrap();
    let ctx = ctx_in(tmp.path());
    let outside = tmp.path().join("precious.jsonl");
    std::fs::write(&outside, "{}").unwrap();
    for h in [Harness::Claude, Harness::Pi, Harness::Copilot] {
        let s = Session {
            harness: h, id: "x".into(), cwd: String::new(), launch_cwd: String::new(),
            title: String::new(), last_user: String::new(), updated_ms: 0,
            file: outside.to_string_lossy().to_string(),
        };
        assert!(providers::delete(&ctx, &s).is_err(), "{h:?} must refuse");
        assert!(outside.exists(), "{h:?} must not delete files outside its store");
    }
    // traversal through ..
    let sneaky = ctx.paths.claude.join("projects").join("..").join("..").join("precious.jsonl");
    std::fs::create_dir_all(ctx.paths.claude.join("projects")).unwrap();
    let s = Session { harness: Harness::Claude, id: "x".into(), cwd: String::new(), launch_cwd: String::new(),
        title: String::new(), last_user: String::new(), updated_ms: 0, file: sneaky.to_string_lossy().to_string() };
    assert!(providers::delete(&ctx, &s).is_err());
    assert!(outside.exists());
}

#[test]
fn copilot_delete_removes_folder_and_index_rows() {
    let tmp = tempfile::tempdir().unwrap();
    let ctx = ctx_in(tmp.path());
    let dir = ctx.paths.copilot.join("session-state").join("sess-1");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("events.jsonl"), "{}\n").unwrap();
    let other = ctx.paths.copilot.join("session-state").join("sess-2");
    std::fs::create_dir_all(&other).unwrap();
    let db = ctx.paths.copilot.join("session-store.db");
    {
        let c = rusqlite::Connection::open(&db).unwrap();
        c.execute_batch("CREATE TABLE sessions(id TEXT PRIMARY KEY); CREATE TABLE turns(session_id TEXT, n INT);
            INSERT INTO sessions VALUES('sess-1'),('sess-2'); INSERT INTO turns VALUES('sess-1',1),('sess-2',1);").unwrap();
    }
    let s = Session { harness: Harness::Copilot, id: "sess-1".into(), cwd: String::new(), launch_cwd: String::new(),
        title: String::new(), last_user: String::new(), updated_ms: 0, file: dir.join("events.jsonl").to_string_lossy().to_string() };
    providers::delete(&ctx, &s).unwrap();
    assert!(!dir.exists() && other.exists());
    let c = rusqlite::Connection::open(&db).unwrap();
    let n: i64 = c.query_row("SELECT count(*) FROM sessions", [], |r| r.get(0)).unwrap();
    let t: i64 = c.query_row("SELECT count(*) FROM turns", [], |r| r.get(0)).unwrap();
    assert_eq!((n, t), (1, 1));
}

#[test]
fn vscode_patch_log_is_replayed_into_a_transcript() {
    use handoff_lib::providers::vscode;
    let tmp = tempfile::tempdir().unwrap();
    let p = Paths::under(tmp.path());
    let ws = p.vscode.join("Code/User/workspaceStorage/abc123");
    let chats = ws.join("chatSessions");
    std::fs::create_dir_all(&chats).unwrap();
    let folder = tmp.path().join("My Proj");
    std::fs::create_dir_all(&folder).unwrap();
    let url = format!("file://{}", folder.to_string_lossy().replace(' ', "%20"));
    std::fs::write(ws.join("workspace.json"), serde_json::json!({ "folder": url }).to_string()).unwrap();

    let big = "x".repeat(200_000); // a huge tool-result patch that must be skipped unparsed
    let lines = vec![
        serde_json::json!({"kind":0,"v":{"version":3,"sessionId":"s1","requests":[],"pendingRequests":[]}}),
        serde_json::json!({"kind":1,"k":["customTitle"],"v":"Fix the colors"}),
        serde_json::json!({"kind":2,"k":["requests"],"v":[{"requestId":"r1","message":{"text":"make it blue","parts":[]},"response":[]}]}),
        serde_json::json!({"kind":2,"k":["requests",0,"response"],"v":[{"value":"I'll update "},{"kind":"inlineReference","inlineReference":{"name":"theme.css"}},{"value":" now."}]}),
        serde_json::json!({"kind":2,"k":["requests",0,"response"],"v":[{"kind":"thinking","value":"hmm"},{"kind":"toolInvocationSerialized","toolId":"x"},{"value":"Done: all blue."}]}),
        serde_json::json!({"kind":1,"k":["requests",0,"result"],"v":{"metadata":{"blob":big}}}),
        // second request is pushed, then its response is replaced via truncate (i) + push
        serde_json::json!({"kind":2,"k":["requests"],"v":[{"requestId":"r2","message":{"text":"and the buttons"},"response":[]}]}),
        serde_json::json!({"kind":2,"k":["requests",1,"response"],"v":[{"value":"draft"}]}),
        serde_json::json!({"kind":2,"k":["requests",1,"response"],"i":0,"v":[{"value":"Buttons are blue too."}]}),
        serde_json::json!({"kind":2,"k":["pendingRequests"],"i":0}),
    ];
    let file = chats.join("s1.jsonl");
    std::fs::write(&file, lines.iter().map(|l| l.to_string()).collect::<Vec<_>>().join("\n")).unwrap();
    // an empty chat must not be listed
    std::fs::write(chats.join("empty.jsonl"), lines[0].to_string()).unwrap();

    let found = vscode::discover(&p);
    assert_eq!(found.len(), 2);
    let sessions: Vec<_> = found.iter().filter_map(|f| vscode::parse(f)).collect();
    assert_eq!(sessions.len(), 1, "empty chats are hidden");
    let s = &sessions[0];
    assert_eq!(s.harness, Harness::VsCode);
    assert_eq!(s.id, "s1");
    assert_eq!(s.title, "Fix the colors");
    assert_eq!(s.launch_cwd, folder.to_string_lossy());

    let t = vscode::transcript(&s.file).unwrap();
    let texts: Vec<_> = t.iter().map(|x| (x.role.as_str(), x.text.as_str())).collect();
    assert_eq!(texts, [
        ("user", "make it blue"),
        ("assistant", "I'll update `theme.css` now.\n\nDone: all blue."),
        ("user", "and the buttons"),
        ("assistant", "Buttons are blue too."),
    ]);

    // and it can be handed to another harness
    let ctx = providers::Ctx { paths: p.clone(), path_env: "/usr/bin:/bin".into() };
    let r = providers::hand_off(&ctx, s, Harness::Claude, None).unwrap();
    assert!(r.converted && r.turns == 4);
    assert!(providers::hand_off(&ctx, s, Harness::VsCode, None).unwrap().converted == false);
}

#[test]
fn percent_decoding() {
    assert_eq!(util::percent_decode("/Users/a%20b/c%C3%A9"), "/Users/a b/cé");
    assert_eq!(util::percent_decode("100%"), "100%");
}

mod settings_tests {
    use handoff_lib::model::Harness;
    use handoff_lib::paths::{describe_with, Paths};
    use handoff_lib::providers::claude;
    use handoff_lib::settings::{normalize_dir, Settings};
    use std::collections::HashMap;

    fn env_of(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let m: HashMap<String, String> = pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        move |k: &str| m.get(k).cloned()
    }

    fn row(settings: &Settings, env: &dyn Fn(&str) -> Option<String>, h: Harness) -> handoff_lib::paths::DirInfo {
        describe_with(settings, env).into_iter().find(|d| d.harness == h).unwrap()
    }

    #[test]
    fn precedence_is_custom_then_env_then_default() {
        let none = env_of(&[]);
        let d = row(&Settings::default(), &none, Harness::Claude);
        assert_eq!(d.source, "default");
        assert!(d.effective_path.ends_with("/.claude"));
        assert_eq!(d.effective_path, d.default_path);

        let with_env = env_of(&[("CLAUDE_HOME", "/data/claude-env")]);
        let d = row(&Settings::default(), &with_env, Harness::Claude);
        assert_eq!((d.source, d.effective_path.as_str()), ("env", "/data/claude-env"));
        assert_eq!(d.fallback_path, "/data/claude-env", "reset returns to the env value");
        assert!(d.default_path.ends_with("/.claude"));

        let mut s = Settings::default();
        s.dirs.insert(Harness::Claude, "/my/claude".into());
        let d = row(&s, &with_env, Harness::Claude);
        assert_eq!((d.source, d.effective_path.as_str()), ("custom", "/my/claude"));
        assert_eq!(d.custom.as_deref(), Some("/my/claude"));
        // other tools are unaffected
        assert_eq!(row(&s, &with_env, Harness::Codex).source, "default");
    }

    #[test]
    fn opencode_default_follows_xdg_data_home() {
        let d = row(&Settings::default(), &env_of(&[("XDG_DATA_HOME", "/xdg")]), Harness::OpenCode);
        assert_eq!(d.effective_path, "/xdg/opencode");
        let d = row(&Settings::default(), &env_of(&[("XDG_DATA_HOME", "/xdg"), ("OPENCODE_DATA_HOME", "/oc")]), Harness::OpenCode);
        assert_eq!((d.source, d.effective_path.as_str()), ("env", "/oc"));
    }

    #[test]
    fn resolved_paths_drive_discovery() {
        let tmp = tempfile::tempdir().unwrap();
        let custom = tmp.path().join("elsewhere/claude-data");
        let mut s = Settings::default();
        s.dirs.insert(Harness::Claude, custom.to_string_lossy().to_string());
        let p = Paths::resolve_with(&s, &env_of(&[]));
        assert_eq!(p.claude, custom);
        let cwd = tmp.path().join("proj");
        std::fs::create_dir_all(&cwd).unwrap();
        let turns = vec![handoff_lib::model::Turn { role: "user".into(), text: "hello there".into() }];
        let written = claude::write(&p, &cwd.to_string_lossy(), &turns).unwrap();
        assert!(written.file.starts_with(&*custom.to_string_lossy()));
        assert_eq!(claude::discover(&p).len(), 1);
        // the default location sees nothing
        let default_paths = Paths::under(tmp.path());
        assert!(claude::discover(&default_paths).is_empty());
    }

    #[test]
    fn normalize_dir_rules() {
        assert_eq!(normalize_dir("  /a/b/  ").unwrap(), "/a/b");
        assert_eq!(normalize_dir("/").unwrap(), "/");
        assert!(normalize_dir("~/x").unwrap().ends_with("/x") && !normalize_dir("~/x").unwrap().contains('~'));
        assert!(normalize_dir("relative/path").is_err());
        assert!(normalize_dir("   ").is_err());
        assert!(normalize_dir("/does/not/exist/yet").is_ok(), "an unmounted drive is allowed");
        let f = tempfile::NamedTempFile::new().unwrap();
        assert!(normalize_dir(&f.path().to_string_lossy()).unwrap_err().contains("file"));
    }

    #[test]
    fn settings_roundtrip_and_garbage_tolerance() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("nested/settings.json");
        let mut s = Settings::default();
        s.dirs.insert(Harness::Pi, "/p".into());
        s.dirs.insert(Harness::VsCode, "/v".into());
        s.save_to(&file).unwrap();
        assert_eq!(Settings::load_from(&file), s);
        std::fs::write(&file, "{ not json").unwrap();
        assert_eq!(Settings::load_from(&file), Settings::default(), "a corrupt file falls back to defaults");
        assert_eq!(Settings::load_from(&tmp.path().join("missing.json")), Settings::default());
    }
}
