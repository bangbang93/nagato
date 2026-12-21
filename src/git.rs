use std::path::Path;
use std::process::Command;

/// 只读调用 git；命令失败或输出为空返回 None。
pub fn git(dir: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!s.is_empty()).then_some(s)
}

/// 把远端 URL 规范成 `host/group/repo`，去掉协议、用户名和 `.git`。
pub fn normalize_remote(url: &str) -> Option<String> {
    let url = url.trim().trim_end_matches('/');
    let url = url.strip_suffix(".git").unwrap_or(url);
    let (auth, path) = if let Some(rest) = url.strip_prefix("git@") {
        rest.split_once(':')?
    } else if let Some(path) = url.strip_prefix("file://") {
        return (!path.is_empty()).then(|| path.to_string());
    } else {
        let rest = url
            .strip_prefix("ssh://")
            .or_else(|| url.strip_prefix("http://"))
            .or_else(|| url.strip_prefix("https://"))?;
        rest.split_once('/')?
    };
    let host = auth.rsplit('@').next()?;
    let path = path.trim_start_matches('/');
    (!path.is_empty()).then(|| format!("{host}/{path}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_common_remote_forms() {
        let want = Some("gitlab.example.com/group/sub/repo".to_string());
        assert_eq!(
            normalize_remote("git@gitlab.example.com:group/sub/repo.git"),
            want
        );
        assert_eq!(
            normalize_remote("ssh://git@gitlab.example.com/group/sub/repo.git"),
            want
        );
        assert_eq!(
            normalize_remote("https://gitlab.example.com/group/sub/repo.git"),
            want
        );
        assert_eq!(
            normalize_remote("https://user:token@gitlab.example.com/group/sub/repo"),
            want
        );
        assert_eq!(
            normalize_remote("git@gitlab.example.com:group/sub/repo/"),
            want
        );
        assert_eq!(
            normalize_remote("file:///srv/git/repo"),
            Some("/srv/git/repo".into())
        );
    }
}
