use handoff_lib::model::*;
use handoff_lib::providers::{self, Ctx};
use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let t = Instant::now();
    let ctx = Ctx::detect();
    eprintln!("ctx {:?}", t.elapsed());
    let t = Instant::now();
    let all = providers::discover_all(&ctx.paths);
    eprintln!("discover {} sessions in {:?}", all.len(), t.elapsed());
    for h in Harness::ALL {
        let n = all.iter().filter(|s| s.harness == h).count();
        println!("{:<10} {:>4} sessions   installed={}", h.name(), n, ctx.installed(h));
    }
    match args.first().map(String::as_str) {
        Some("list") => {
            for s in all.iter().take(args.get(1).and_then(|n| n.parse().ok()).unwrap_or(15)) {
                println!("{:?} {} | {} | {} | {}", s.harness, &s.id[..8.min(s.id.len())], s.launch_cwd, s.updated_ms, s.title);
            }
        }
        Some("turns") => {
            // turns <harness> <id-prefix>   (read-only: prints counts and timing, no content)
            let h: Harness = serde_json::from_str(&format!("\"{}\"", args[1])).unwrap();
            let s = all.iter().find(|s| s.harness == h && s.id.starts_with(&args[2])).expect("no such session");
            let t = Instant::now();
            let turns = providers::transcript(&ctx, s).unwrap();
            let users = turns.iter().filter(|t| t.role == "user").count();
            println!("{} turns ({} user) in {:?}; file {} MB", turns.len(), users, t.elapsed(), std::fs::metadata(&s.file).map(|m| m.len() / 1_000_000).unwrap_or(0));
        }
        Some("launch") => {
            // launch <cwd> <proof-file>
            let argv = vec!["sh".to_string(), "-c".into(), format!("pwd > {}; echo $PATH >> {}; which claude codex pi opencode >> {}", args[2], args[2], args[2])];
            handoff_lib::launch::open_in_terminal(&ctx, "terminal", &args[1], &argv, "Handoff launch test").unwrap();
            println!("launched");
        }
        Some("synth") => {
            // synth <harness> <cwd>
            let h: Harness = serde_json::from_str(&format!("\"{}\"", args[1])).unwrap();
            let turns = vec![
                Turn { role: "user".into(), text: "Remember this code word: PINEAPPLE-42. Reply OK.".into() },
                Turn { role: "assistant".into(), text: "OK, I will remember PINEAPPLE-42.".into() },
                Turn { role: "user".into(), text: "Also remember the number 7731.".into() },
                Turn { role: "assistant".into(), text: "Got it: 7731.".into() },
            ];
            let s = providers::write(&ctx, h, &args[2], &turns).unwrap();
            println!("synth {:?} id={} file={}", s.harness, s.id, s.file);
        }
        Some("handoff") => {
            // handoff <harness> <id-prefix> <target>
            let h: Harness = serde_json::from_str(&format!("\"{}\"", args[1])).unwrap();
            let t: Harness = serde_json::from_str(&format!("\"{}\"", args[3])).unwrap();
            let s = all.iter().find(|s| s.harness == h && s.id.starts_with(&args[2])).expect("no such session");
            let turns = providers::transcript(&ctx, s).unwrap();
            println!("source turns: {}", turns.len());
            let r = providers::hand_off(&ctx, s, t, None).unwrap();
            println!("written: {:?} id={} file={}", r.session.harness, r.session.id, r.session.file);
            println!("resume: {:?}", providers::resume_argv(&r.session));
            println!("cwd: {}", r.session.launch_cwd);
        }
        _ => {}
    }
}
