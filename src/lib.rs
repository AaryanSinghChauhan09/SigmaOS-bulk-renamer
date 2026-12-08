//! SigmaOS-bulk-renamer — batch file rename planner.
//!
//! Rule-based renaming: strip/replace substrings, prefix/suffix,
//! case transforms, sequential numbering, and trim. Produces a
//! dry-run plan with collision detection before any rename.
//! Inspired by `rename`(1) and mmv conventions.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
pub enum Rule {
    StripPrefix(String),
    StripSuffix(String),
    Replace { from: String, to: String },
    Prefix(String),
    Suffix(String),
    Lowercase,
    Uppercase,
    TitleCase,
    Trim,
    Number { start: u64, width: usize, ext: bool }, // insert before ext
    SetExtension(String),
}

#[derive(Debug, Clone)]
pub struct Rename {
    pub from: PathBuf,
    pub to: PathBuf,
    pub changed: bool,
}

/// Apply rules to a file name (not path).
pub fn apply_rules(name: &str, rules: &[Rule]) -> String {
    let mut stem;
    let mut ext = String::new();
    // split extension once at start
    if let Some(dot) = name.rfind('.') {
        if dot > 0 {
            stem = name[..dot].to_string();
            ext = name[dot..].to_string();
        } else {
            stem = name.to_string();
        }
    } else {
        stem = name.to_string();
    }

    for r in rules {
        match r {
            Rule::StripPrefix(p) => {
                if stem.starts_with(p.as_str()) {
                    stem = stem[p.len()..].to_string();
                }
            }
            Rule::StripSuffix(s) => {
                if stem.ends_with(s.as_str()) {
                    stem = stem[..stem.len() - s.len()].to_string();
                }
            }
            Rule::Replace { from, to } => {
                stem = stem.replace(from.as_str(), to);
            }
            Rule::Prefix(p) => stem = format!("{p}{stem}"),
            Rule::Suffix(s) => stem = format!("{stem}{s}"),
            Rule::Lowercase => {
                stem = stem.to_lowercase();
                ext = ext.to_lowercase();
            }
            Rule::Uppercase => {
                stem = stem.to_uppercase();
                ext = ext.to_uppercase();
            }
            Rule::TitleCase => {
                stem = stem
                    .split_whitespace()
                    .map(|w| {
                        let mut c = w.chars();
                        match c.next() {
                            Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                            None => String::new(),
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(" ");
            }
            Rule::Trim => stem = stem.trim().to_string(),
            Rule::SetExtension(e) => {
                ext = format!(".{}", e.trim_start_matches('.'));
            }
            Rule::Number { .. } => {} // handled in plan()
        }
    }
    format!("{stem}{ext}")
}

/// Scan a directory (non-recursive) and build a rename plan.
pub fn plan(dir: &Path, rules: &[Rule], recursive: bool) -> Vec<Rename> {
    let mut files = Vec::new();
    collect(dir, recursive, &mut files);
    files.sort();
    let mut renames = Vec::new();
    let mut counter = 0u64;
    let has_number = rules.iter().any(|r| matches!(r, Rule::Number { .. }));
    let (start, width, num_ext) = rules
        .iter()
        .find_map(|r| {
            if let Rule::Number { start, width, ext } = r {
                Some((*start, *width, *ext))
            } else {
                None
            }
        })
        .unwrap_or((1, 3, false));

    // first pass: names after rules
    let mut proposed: Vec<String> = Vec::new();
    for f in &files {
        let name = f
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let mut new_name = apply_rules(&name, rules);
        if has_number {
            counter += 1;
            let num = format!("{:0width$}", counter + start - 1, width = width);
            if num_ext {
                new_name = format!("{num}{new_name}");
            } else if let Some(dot) = new_name.rfind('.') {
                new_name = format!("{}{num}{}", &new_name[..dot], &new_name[dot..]);
                // actually insert before ext: stem + num + ext
                new_name = format!(
                    "{}{}{}",
                    &new_name[..new_name.rfind('.').unwrap()],
                    num,
                    &new_name[new_name.rfind('.').unwrap()..]
                );
            } else {
                new_name = format!("{new_name}{num}");
            }
        }
        proposed.push(new_name);
    }
    // collision detection: duplicates in proposed names within same dir
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    for p in &proposed {
        *seen.entry(p.clone()).or_insert(0) += 1;
    }
    for (i, f) in files.iter().enumerate() {
        let orig = f
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let new_name = &proposed[i];
        let to = f.with_file_name(new_name);
        let changed = new_name != &orig;
        renames.push(Rename {
            from: f.clone(),
            to,
            changed,
        });
    }
    let collisions: Vec<String> = seen
        .iter()
        .filter(|(_, n)| **n > 1)
        .map(|(k, _)| k.clone())
        .collect();
    if !collisions.is_empty() {
        // mark by appending warning into a side channel — return via plan_notes
    }
    renames
}

fn collect(dir: &Path, recursive: bool, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            if recursive {
                collect(&p, recursive, out);
            }
        } else if p.is_file() {
            out.push(p);
        }
    }
}

/// Detect name collisions in a plan (same target from different sources
/// in same parent dir).
pub fn collisions(plan: &[Rename]) -> Vec<(PathBuf, usize)> {
    let mut m: BTreeMap<PathBuf, usize> = BTreeMap::new();
    for r in plan.iter().filter(|r| r.changed) {
        *m.entry(r.to.clone()).or_insert(0) += 1;
    }
    m.into_iter().filter(|(_, n)| *n > 1).collect()
}

/// Apply plan (actually rename). Returns count.
pub fn apply(plan: &[Rename]) -> Result<usize, String> {
    let mut n = 0;
    for r in plan.iter().filter(|r| r.changed) {
        std::fs::rename(&r.from, &r.to).map_err(|e| format!("{}: {e}", r.from.display()))?;
        n += 1;
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn applies_rules() {
        assert_eq!(
            apply_rules("photo 001.jpg", &[Rule::Trim, Rule::Lowercase]),
            "photo 001.jpg"
        );
        assert_eq!(
            apply_rules(
                "IMG_1234.HEIC",
                &[Rule::Prefix("vacation-".into()), Rule::Lowercase]
            ),
            "vacation-img_1234.heic"
        );
        assert_eq!(
            apply_rules("report.final.pdf", &[Rule::SetExtension("txt".into())]),
            "report.final.txt"
        );
        assert_eq!(apply_rules("  spaced  .txt", &[Rule::Trim]), "spaced.txt");
    }

    #[test]
    fn plans_renames() {
        let d = std::env::temp_dir().join("br-test");
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("a.txt"), "").unwrap();
        fs::write(d.join("b.txt"), "").unwrap();
        let p = plan(
            &d,
            &[
                Rule::Prefix("new-".into()),
                Rule::Number {
                    start: 1,
                    width: 2,
                    ext: false,
                },
            ],
            false,
        );
        let names: Vec<String> = p
            .iter()
            .map(|r| r.to.file_name().unwrap().to_string_lossy().to_string())
            .collect();
        assert!(names.iter().any(|n| n.contains("new-") && n.contains("01")));
        assert!(p.iter().all(|r| r.changed));
        fs::remove_dir_all(&d).ok();
    }

    #[test]
    fn detects_collisions() {
        let d = std::env::temp_dir().join("br-col");
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("a.txt"), "").unwrap();
        fs::write(d.join("a.md"), "").unwrap();
        // strip extensions differently? both -> same name via SetExtension
        let p = plan(&d, &[Rule::SetExtension("bin".into())], false);
        // a.txt->a.bin, a.md->a.bin collision
        assert_eq!(collisions(&p).len(), 1);
        fs::remove_dir_all(&d).ok();
    }
}
