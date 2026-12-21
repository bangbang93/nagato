use crate::model::{Report, Row};

pub struct Hit {
    pub path: String,
    pub desc: String,
}

pub fn resolve(report: &Report, phrase: &str) -> Vec<Hit> {
    let q = phrase.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let tokens: Vec<&str> = q.split_whitespace().collect();
    let mut scored: Vec<(usize, &Row)> = report
        .all_rows()
        .filter(|r| !r.missing)
        .filter_map(|r| score(r, &q, &tokens).map(|s| (s, r)))
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.path.cmp(&b.1.path)));
    scored
        .into_iter()
        .take(5)
        .map(|(_, r)| Hit {
            path: r.path.clone(),
            desc: r.desc.clone(),
        })
        .collect()
}

/// 分值即匹配位置的优先级，多词全部命中垫底。
fn score(r: &Row, q: &str, tokens: &[&str]) -> Option<usize> {
    let aliases: Vec<String> = r.aliases.iter().map(|a| a.to_lowercase()).collect();
    let desc = r.desc.to_lowercase();
    let path = r.path.to_lowercase();
    let base = path.rsplit('/').next().unwrap_or(&path);
    let notes = r.notes.join(" ").to_lowercase();
    let best = if aliases.iter().any(|a| a == q) {
        100
    } else if base == q {
        90
    } else if aliases.iter().any(|a| a.contains(q)) {
        80
    } else if desc.contains(q) {
        60
    } else if base.contains(q) {
        40
    } else if path.contains(q) {
        30
    } else if notes.contains(q) {
        20
    } else if tokens.len() > 1 {
        let hay = format!("{path} {desc} {} {notes}", aliases.join(" "));
        return tokens.iter().all(|t| hay.contains(t)).then_some(15);
    } else {
        0
    };
    (best > 0).then_some(best)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(path: &str, desc: &str, aliases: &[&str]) -> Row {
        Row {
            path: path.to_string(),
            kind: "repo",
            desc: desc.to_string(),
            draft: false,
            section: None,
            head: "2026-01-01".into(),
            branch: None,
            remote: None,
            aliases: aliases.iter().map(|s| s.to_string()).collect(),
            notes: vec![],
            worktrees: vec![],
            missing: false,
        }
    }

    #[test]
    fn alias_outranks_desc_and_path() {
        let rows = vec![
            row("infra/notifier", "通知服务", &[]),
            row("infra/mail-svc", "notifier 的替代品", &[]),
            row("x/y", "邮件", &["notifier"]),
        ];
        let report = Report {
            title: "t".into(),
            roots: vec![],
            snapshot: String::new(),
            repo_count: 3,
            worktree_count: 0,
            preamble: None,
            sections: vec![],
            unassigned: rows,
            todo: vec![],
            missing: vec![],
        };
        let hits = resolve(&report, "NOTIFIER");
        assert_eq!(hits[0].path, "x/y");
        assert_eq!(hits[1].path, "infra/notifier");
        assert_eq!(hits[2].path, "infra/mail-svc");
        assert!(resolve(&report, "nothing-here").is_empty());
    }
}
