use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

fn git(dir: &Path, args: &[&str]) {
    let ok = Command::new("git")
        .args(["-C", &dir.to_string_lossy()])
        .args(args)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@t")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@t")
        .status()
        .expect("git")
        .success();
    assert!(ok, "git {args:?}");
}

fn repo(dir: &Path, readme: &str) {
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join("README.md"), readme).unwrap();
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["add", "."]);
    git(dir, &["commit", "-q", "-m", "init"]);
}

fn nagato(root: &Path, args: &[&str]) -> (bool, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_nagato"))
        .args(args)
        .arg("--root")
        .arg(root)
        .output()
        .unwrap();
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn index(home: &Path) -> String {
    fs::read_to_string(home.join("INDEX.md")).unwrap()
}

#[test]
fn worktrees_attach_and_rows_move_between_sections() {
    let ws = tempfile::tempdir().unwrap();
    let root = ws.path().to_path_buf();
    repo(&root.join("a"), "# Alpha\n");
    repo(&root.join("nested/b"), "# Beta\n");
    repo(&root.join("build"), "# named like a pruned dir\n");
    git(
        &root.join("a"),
        &[
            "worktree",
            "add",
            "-q",
            &root.join("a-wt").to_string_lossy(),
            "-b",
            "feat",
        ],
    );
    let home = root.join(".nagato");

    let (ok, out, err) = nagato(&root, &["init"]);
    assert!(ok, "{err}");
    assert!(out.contains("3 个仓库，1 个 worktree"), "{out}");
    let text = index(&home);
    assert!(text.contains("| `nested/b` | ⚠️ draft: Beta |"), "{text}");
    assert!(text.contains("| `build` |"), "{text}");
    assert!(text.contains("worktree: `a-wt`（feat）"), "{text}");
    assert!(
        !text.contains("| `a-wt` |"),
        "worktree 不该单独成行：{text}"
    );

    let mut overlay = fs::read_to_string(home.join("nagato.toml")).unwrap();
    overlay.push_str(
        "[\"a\"]\nsection = \"main\"\ndesc = \"Alpha 服务\"\naliases = [\"阿尔法\"]\n\n[\"nested/b\"]\nsection = \"main\"\ndesc = \"Beta\"\n",
    );
    fs::write(home.join("nagato.toml"), overlay).unwrap();
    let (ok, _, err) = nagato(&root, &["update"]);
    assert!(ok, "{err}");
    let text = index(&home);
    assert!(text.contains("| `a` | Alpha 服务 |"), "{text}");
    assert!(text.contains("| `nested/b` | Beta |"), "{text}");
    assert!(!text.contains("| `nested/b` | ⚠️"), "{text}");

    let (ok, out, _) = nagato(&root, &["resolve", "阿尔法"]);
    assert!(ok);
    assert!(out.starts_with("`a`\tAlpha 服务"), "{out}");
    let (ok, _, _) = nagato(&root, &["resolve", "zzz"]);
    assert!(!ok);

    fs::remove_dir_all(root.join("nested")).unwrap();
    nagato(&root, &["update"]);
    let text = index(&home);
    assert!(text.contains("## 已失效"), "{text}");
    assert!(text.contains("| `nested/b` | Beta |"), "{text}");
    assert!(
        !text.contains("| `nested/b` | Beta | 20"),
        "失效行不该有提交日期：{text}"
    );

    let (_, out, _) = nagato(&root, &["check"]);
    assert!(
        out.contains("已失效") && out.contains("`nested/b`"),
        "{out}"
    );
    let (_, out, _) = nagato(&root, &["todo"]);
    assert!(out.contains("[\"build\"]"), "{out}");

    fs::write(home.join("nagato.toml"), "[workspace]\ntitle = \"x\"\n\n[[section]]\nid = \"main\"\ntitle = \"M\"\n\n[\"a\"]\nsection = \"main\"\ndesc = \"Alpha\"\n").unwrap();
    fs::remove_dir_all(root.join("build")).unwrap();
    let (_, out, _) = nagato(&root, &["check"]);
    assert!(out.is_empty(), "没有待补和失效时 check 必须无输出：{out}");

    nagato(&root, &["update"]);
    let before = fs::metadata(home.join("INDEX.md"))
        .unwrap()
        .modified()
        .unwrap();
    std::thread::sleep(Duration::from_millis(1100));
    nagato(&root, &["update"]);
    let after = fs::metadata(home.join("INDEX.md"))
        .unwrap()
        .modified()
        .unwrap();
    assert_eq!(before, after, "内容没变不该重写 INDEX.md");
}

#[test]
fn multiple_roots_get_prefixes_and_reject_duplicates() {
    let ws = tempfile::tempdir().unwrap();
    let work = ws.path().join("work");
    let dev = ws.path().join("dev");
    repo(&work.join("a"), "# A\n");
    repo(&dev.join("b"), "# B\n");
    repo(&dev.join("nested/c"), "# C\n");
    let home = ws.path().join("home");
    fs::create_dir_all(&home).unwrap();
    fs::write(
        home.join("nagato.toml"),
        format!(
            "[workspace]\nroots = [{{ path = \"{}\" }}, {{ path = \"{}\", name = \"dev\" }}]\n",
            work.display(),
            dev.display()
        ),
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_nagato"))
        .args(["update", "--home"])
        .arg(&home)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = fs::read_to_string(home.join("INDEX.md")).unwrap();
    assert!(text.contains("| `a` |"), "{text}");
    assert!(text.contains("| `dev/b` |"), "{text}");
    assert!(text.contains("| `dev/nested/c` |"), "{text}");
    assert!(text.contains("3 个仓库"), "{text}");

    repo(&dev.join("a"), "# duplicate\n");
    let out = Command::new(env!("CARGO_BIN_EXE_nagato"))
        .args(["update", "--home"])
        .arg(&home)
        .arg("--root")
        .arg(&work)
        .arg("--root")
        .arg(&dev)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("重名") && err.contains("`a`"), "{err}");
}

#[test]
fn home_outside_workspace_reads_root_from_overlay() {
    let ws = tempfile::tempdir().unwrap();
    let root = ws.path().join("code");
    repo(&root.join("a"), "# Alpha\n");
    let home: PathBuf = ws.path().join("elsewhere");
    fs::create_dir_all(&home).unwrap();
    fs::write(
        home.join("nagato.toml"),
        format!(
            "[workspace]\nroot = \"{}\"\nindex = \"map.md\"\n",
            root.display()
        ),
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_nagato"))
        .args(["update", "--home"])
        .arg(&home)
        .current_dir(ws.path())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = fs::read_to_string(home.join("map.md")).unwrap();
    assert!(text.contains("| `a` |"), "{text}");
    assert!(
        !root.join(".nagato").exists(),
        "home 在工作区外时不该往工作区写东西"
    );
}
