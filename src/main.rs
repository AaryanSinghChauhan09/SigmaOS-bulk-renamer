use sigmaos_bulk_renamer::*;
use std::path::Path;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let dir = args.get(1).map(String::as_str).unwrap_or(".");
    // simple CLI: --prefix X --suffix Y --lower --number --apply
    let mut rules = Vec::new();
    let mut apply_flag = false;
    let mut i = 2;
    while i < args.len() {
        match args[i].as_str() {
            "--prefix" => {
                rules.push(Rule::Prefix(args.get(i + 1).cloned().unwrap_or_default()));
                i += 1;
            }
            "--suffix" => {
                rules.push(Rule::Suffix(args.get(i + 1).cloned().unwrap_or_default()));
                i += 1;
            }
            "--replace" => {
                let spec = args.get(i + 1).cloned().unwrap_or_default();
                if let Some((f, t)) = spec.split_once(':') {
                    rules.push(Rule::Replace {
                        from: f.into(),
                        to: t.into(),
                    });
                }
                i += 1;
            }
            "--lower" => rules.push(Rule::Lowercase),
            "--upper" => rules.push(Rule::Uppercase),
            "--title" => rules.push(Rule::TitleCase),
            "--number" => rules.push(Rule::Number {
                start: 1,
                width: 3,
                ext: false,
            }),
            "--ext" => {
                if let Some(Rule::Number { .. }) = rules.last_mut() { /* noop */ }
            }
            "--apply" => apply_flag = true,
            _ => {}
        }
        i += 1;
    }
    let plan = plan(Path::new(dir), &rules, false);
    let changed: Vec<_> = plan.iter().filter(|r| r.changed).collect();
    println!("{} files, {} would change", plan.len(), changed.len());
    for r in changed.iter().take(20) {
        println!("  {} -> {}", r.from.display(), r.to.display());
    }
    let cols = collisions(&plan);
    if !cols.is_empty() {
        println!("COLLISIONS: {}", cols.len());
        for (t, n) in cols.iter().take(5) {
            println!("  {} x{n}", t.display());
        }
    }
    if apply_flag && cols.is_empty() {
        match apply(&plan) {
            Ok(n) => println!("applied {n} renames"),
            Err(e) => eprintln!("apply error: {e}"),
        }
    } else if apply_flag {
        eprintln!("refusing to apply: collisions present");
    }
}
