use super::support::{
    base, command, fixture, launched, stop_tracing_git_events, trace_file, trace_git_events,
    trace_size,
};
use gitviewer_lib::{
    error::Result,
    git,
    repo::{Registry, Repo, Repository},
    search::{
        self, DEFAULT_LIMIT, FileMatch, FileSearch, FileSearchResult, MAX_LIMIT, SUPERSEDED,
        index::{Refresh, Request},
    },
};
use std::path::Path;

const RANKING_FILES: [&str; 8] = [
    "tests/Functional/Favourites/FavouritesListPropertySourceMySQLTest.php",
    "tests/Unit/Property/SourceMySQLTest.php",
    "tests/Unit/Sources/MySQL/Property/PropertySourceMySQLTest.php",
    "src/Sources/MySQL/Property/PropertySourceMySQL.php",
    ".gitignore",
    "scripts/copy.js",
    "src/components/shell/CommandPalette.tsx",
    "src/lib/app-shell.ts",
];
const PSM_NAME_START: u32 = 27;
const PSM_SOURCE_OFFSET: u32 = 8;
const PSM_MYSQL_OFFSET: u32 = 14;

fn write_files(root: &Path, paths: &[&str]) {
    for path in paths {
        let file = root.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, "").unwrap();
    }
}

fn tracked(text: &str) -> FileSearch<'_> {
    FileSearch {
        query: text,
        ignored: false,
        limit: None,
    }
}

fn with_ignored(text: &str) -> FileSearch<'_> {
    FileSearch {
        query: text,
        ignored: true,
        limit: None,
    }
}

async fn paths(repo: &Repo, query: &str) -> Vec<String> {
    let found = search::files(repo, tracked(query)).await.unwrap();
    found.matches.into_iter().map(|found| found.path).collect()
}

async fn first(repo: &Repo, query: &str) -> FileMatch {
    let found = search::files(repo, tracked(query)).await.unwrap();
    found.matches.into_iter().next().unwrap()
}

#[tokio::test]
async fn fuzzy_queries_rank_file_names_above_matches_spread_across_folders() {
    let (dir, repo) = fixture().await;
    write_files(dir.path(), &RANKING_FILES);
    write_files(dir.path(), &["src/app.ts", "README.md"]);
    assert_eq!(
        paths(&repo, "propertysourcemysql").await,
        [
            "src/Sources/MySQL/Property/PropertySourceMySQL.php",
            "tests/Unit/Sources/MySQL/Property/PropertySourceMySQLTest.php",
            "tests/Functional/Favourites/FavouritesListPropertySourceMySQLTest.php",
            "tests/Unit/Property/SourceMySQLTest.php",
        ]
    );
    assert_eq!(paths(&repo, "gitignore").await, [".gitignore"]);
    assert_eq!(
        paths(&repo, " sapt ").await[..2],
        ["src/app.ts", "src/lib/app-shell.ts"]
    );
    assert_eq!(
        first(&repo, "cp").await.path,
        "src/components/shell/CommandPalette.tsx"
    );
    assert_eq!(
        first(&repo, "fpsm").await.path,
        "tests/Functional/Favourites/FavouritesListPropertySourceMySQLTest.php"
    );
    assert!(paths(&repo, "xyz").await.is_empty());
}

#[tokio::test]
async fn fuzzy_terms_match_in_any_order_and_report_utf16_positions() {
    let (dir, repo) = fixture().await;
    write_files(dir.path(), &RANKING_FILES);
    write_files(dir.path(), &["docs/naïve/été.md"]);
    assert_eq!(
        first(&repo, "mysql prop").await.path,
        "src/Sources/MySQL/Property/PropertySourceMySQL.php"
    );
    let exact = search::files(
        &repo,
        tracked("src/Sources/MySQL/Property/PropertySourceMySQL.php"),
    )
    .await
    .unwrap();
    assert_eq!(exact.total, 1);
    let psm = paths(&repo, "psm").await;
    assert_eq!(psm[0], "src/Sources/MySQL/Property/PropertySourceMySQL.php");
    assert_eq!(
        first(&repo, "psm").await.positions,
        [
            PSM_NAME_START,
            PSM_NAME_START + PSM_SOURCE_OFFSET,
            PSM_NAME_START + PSM_MYSQL_OFFSET,
        ]
    );
    let accented = first(&repo, "été").await;
    assert_eq!(accented.path, "docs/naïve/été.md");
    assert_eq!(accented.positions, [11, 12, 13]);
}

#[tokio::test]
async fn literal_name_matches_rank_above_scattered_fuzzy_matches() {
    let (dir, repo) = fixture().await;
    write_files(
        dir.path(),
        &[
            "node_modules/type-utils/dist/propertyTypes.d.ts",
            "node_modules/es-toolkit/compat/property.d.ts",
            "public/suite/Http/DTO/PropertyDto.php.html",
            "app/Http/Search/SearchPropertyDto.php",
            "app/DTO/PropertyDto.php",
        ],
    );
    assert_eq!(
        paths(&repo, "propertydt").await[..3],
        [
            "app/DTO/PropertyDto.php",
            "public/suite/Http/DTO/PropertyDto.php.html",
            "app/Http/Search/SearchPropertyDto.php",
        ]
    );
    let prefix = first(&repo, "propertydt").await;
    assert_eq!(prefix.positions, (8..18).collect::<Vec<u32>>());
}

#[tokio::test]
async fn wildcard_and_folder_queries_match_path_segments() {
    let (dir, repo) = fixture().await;
    write_files(dir.path(), &RANKING_FILES);
    write_files(
        dir.path(),
        &["src/a1b.ts", "src/a12b.ts", "src/components/Button.tsx"],
    );
    assert_eq!(paths(&repo, "*.php").await.len(), 4);
    assert_eq!(
        paths(&repo, "Property*Test.php").await,
        ["tests/Unit/Sources/MySQL/Property/PropertySourceMySQLTest.php"]
    );
    assert_eq!(paths(&repo, "a?b.ts").await, ["src/a1b.ts"]);
    assert_eq!(
        paths(&repo, "MySQL/*Source*.php").await,
        [
            "src/Sources/MySQL/Property/PropertySourceMySQL.php",
            "tests/Unit/Sources/MySQL/Property/PropertySourceMySQLTest.php",
        ]
    );
    assert_eq!(
        paths(&repo, "src\\components\\").await,
        [
            "src/components/Button.tsx",
            "src/components/shell/CommandPalette.tsx",
        ]
    );
    assert_eq!(
        paths(&repo, "prop* mysql").await[0],
        "src/Sources/MySQL/Property/PropertySourceMySQL.php"
    );
    let highlighted = first(&repo, "comp/b*").await;
    assert_eq!(highlighted.path, "src/components/Button.tsx");
    assert_eq!(highlighted.positions, [4, 5, 6, 7, 15]);
}

#[tokio::test]
async fn structured_queries_match_literal_tiers_and_decomposed_names() {
    let (dir, repo) = fixture().await;
    command(dir.path(), &["config", "core.precomposeunicode", "false"]).await;
    write_files(
        dir.path(),
        &[
            "src/app.ts",
            "src/application/main.ts",
            "lib/sapper/apple.ts",
            "docs/cafe\u{301}/menu.md",
        ],
    );
    assert_eq!(paths(&repo, "src/app").await, ["src/app.ts"]);
    assert_eq!(paths(&repo, "s/apl").await, ["lib/sapper/apple.ts"]);
    assert_eq!(
        paths(&repo, "app lic/main").await,
        ["src/application/main.ts"]
    );
    let decomposed = first(&repo, "café/").await;
    assert_eq!(decomposed.path, "docs/cafe\u{301}/menu.md");
    assert_eq!(decomposed.positions, [5, 6, 7, 8, 9]);
    assert_eq!(paths(&repo, "  /  ").await.len(), 4);
}

#[tokio::test]
async fn empty_queries_list_files_and_limits_bound_the_result() {
    let (dir, repo) = fixture().await;
    let many: Vec<String> = (0..MAX_LIMIT + 1)
        .map(|number| format!("files/file{number:03}.txt"))
        .collect();
    let names: Vec<&str> = many.iter().map(String::as_str).collect();
    write_files(dir.path(), &names);
    let everything = search::files(&repo, tracked("")).await.unwrap();
    assert_eq!(everything.total, MAX_LIMIT + 1);
    assert_eq!(everything.matches.len(), DEFAULT_LIMIT);
    assert!(everything.matches[0].positions.is_empty());
    let unbounded = FileSearch {
        query: "file",
        ignored: false,
        limit: Some(usize::MAX),
    };
    let capped = search::files(&repo, unbounded).await.unwrap();
    assert_eq!(capped.total, MAX_LIMIT + 1);
    assert_eq!(capped.matches.len(), MAX_LIMIT);
    let at_least_one = FileSearch {
        query: "*.txt",
        ignored: false,
        limit: Some(0),
    };
    assert_eq!(
        search::files(&repo, at_least_one)
            .await
            .unwrap()
            .matches
            .len(),
        1
    );
}

#[tokio::test]
async fn a_current_list_answers_until_a_refresh_replaces_it() {
    let (dir, repo) = fixture().await;
    std::fs::write(dir.path().join(".gitignore"), "ignored/\n").unwrap();
    write_files(dir.path(), &["kept.txt", "ignored/secret.txt"]);
    let trace = trace_file(&dir, "search");
    trace_git_events(&trace);
    let from = trace_size(&trace);
    assert_eq!(paths(&repo, "kept").await, ["kept.txt"]);
    assert_eq!(paths(&repo, "secret").await, Vec::<String>::new());
    let ignored = search::files(&repo, with_ignored("secret")).await.unwrap();
    assert_eq!(ignored.matches[0].path, "ignored/secret.txt");
    write_files(dir.path(), &["added.txt"]);
    assert!(Refresh::claim(&repo, false).is_none());
    repo.file_index.mark_stale_ignored();
    assert!(Refresh::claim(&repo, false).is_none());
    repo.file_index.mark_stale_all();
    assert!(paths(&repo, "added").await.is_empty());
    let refresh = Refresh::claim(&repo, false).unwrap();
    assert!(Refresh::claim(&repo, false).is_none());
    refresh.run().await.unwrap();
    assert!(!refresh.release().outdated_again);
    assert_eq!(paths(&repo, "added").await, ["added.txt"]);
    stop_tracing_git_events();
    assert_eq!(launched(&trace, from, "ls-files"), 0);
    assert_eq!(launched(&trace, from, "config"), 1);
}

#[tokio::test]
async fn a_failed_listing_is_retried_and_keeps_the_current_list() {
    let (dir, repo) = fixture().await;
    write_files(dir.path(), &["kept.txt"]);
    let index = dir.path().join(".git").join("index");
    std::fs::write(&index, "not an index").unwrap();
    assert!(search::files(&repo, tracked("kept")).await.is_err());
    std::fs::remove_file(&index).unwrap();
    assert_eq!(paths(&repo, "kept").await, ["kept.txt"]);
    std::fs::write(&index, "not an index").unwrap();
    repo.file_index.mark_stale_all();
    let refresh = Refresh::claim(&repo, false).unwrap();
    assert!(refresh.run().await.is_err());
    assert!(refresh.release().outdated_again);
    assert_eq!(paths(&repo, "kept").await, ["kept.txt"]);
}

async fn search_for_kept(repo: Repository) -> Result<FileSearchResult> {
    search::files(&repo, tracked("kept")).await
}

#[tokio::test]
async fn a_newer_search_supersedes_one_still_running() {
    let (dir, repo) = fixture().await;
    write_files(dir.path(), &["kept.txt"]);
    let running = tokio::spawn(search_for_kept(repo.clone()));
    tokio::task::yield_now().await;
    repo.file_index.issue_ticket();
    let superseded = running.await.unwrap().unwrap_err();
    assert_eq!(superseded.category, SUPERSEDED);
    assert_eq!(paths(&repo, "kept").await, ["kept.txt"]);
}

#[tokio::test]
async fn a_replaced_search_does_not_build_the_list() {
    let (_dir, repo) = fixture().await;
    let replaced = repo.file_index.issue_ticket();
    repo.file_index.issue_ticket();
    let request = Request {
        ignored: false,
        ticket: &replaced,
    };
    let refused = repo.file_index.snapshot(&repo, request).await.unwrap_err();
    assert_eq!(refused.category, SUPERSEDED);
    repo.file_index.mark_stale_all();
    assert!(Refresh::claim(&repo, false).is_none());
}

async fn listed_by_git(root: &Path, ignored: bool) -> Vec<String> {
    let mut arguments = vec!["ls-files", "--cached", "--others", "-z"];
    if !ignored {
        arguments.push("--exclude-standard");
    }
    let mut listed = git::nul_list(root, &arguments).await.unwrap();
    listed.sort_unstable();
    listed.dedup();
    listed
}

async fn listed_by_search(repo: &Repo, ignored: bool) -> Vec<String> {
    let ticket = repo.file_index.issue_ticket();
    let request = Request {
        ignored,
        ticket: &ticket,
    };
    let files = repo.file_index.snapshot(repo, request).await.unwrap();
    files
        .entries
        .iter()
        .map(|entry| entry.path.clone())
        .collect()
}

async fn assert_lists_match_git(repo: &Repo) {
    for ignored in [false, true] {
        assert_eq!(
            listed_by_search(repo, ignored).await,
            listed_by_git(&repo.root, ignored).await,
            "ignored files included: {ignored}"
        );
    }
}

async fn nested_repository(root: &Path, name: &str) {
    let nested = root.join(name);
    std::fs::create_dir_all(&nested).unwrap();
    command(&nested, &["init", "--initial-branch=main"]).await;
    write_files(&nested, &["inside.txt"]);
    command(&nested, &["add", "."]).await;
    command(
        &nested,
        &[
            "-c",
            "user.name=Fixture Author",
            "-c",
            "user.email=fixture@example.invalid",
            "commit",
            "-m",
            "Nested",
        ],
    )
    .await;
}

#[cfg(unix)]
fn link_files_and_folders(root: &Path) {
    std::os::unix::fs::symlink("kept.txt", root.join("file-link")).unwrap();
    std::os::unix::fs::symlink("src", root.join("folder-link")).unwrap();
}

#[cfg(not(unix))]
fn link_files_and_folders(_root: &Path) {}

fn write_ignore_rules(root: &Path) {
    std::fs::write(
        root.join(".gitignore"),
        "*.log\n!important.log\n/build/\n/tracked-ignored.txt\n",
    )
    .unwrap();
    std::fs::write(root.join("src/.gitignore"), "!debug.log\ngenerated/*\n").unwrap();
    std::fs::write(root.join(".git/info/exclude"), "/private/\n").unwrap();
    std::fs::write(root.join("shared-excludes"), "*.shared\n/anchored.txt\n").unwrap();
}

#[tokio::test]
async fn the_file_list_matches_git() {
    let (dir, repo) = fixture().await;
    let root = dir.path();
    write_files(
        root,
        &[
            ".env",
            ".hidden/file.txt",
            ".ignore",
            "kept.txt",
            "deleted.txt",
            "tracked-ignored.txt",
            "trace.log",
            "important.log",
            "build/out.js",
            "private/notes.txt",
            "one.shared",
            "anchored.txt",
            "src/anchored.txt",
            "src/debug.log",
            "src/other.log",
            "src/build/kept.js",
            "src/generated/code.ts",
            "docs/cafe\u{301}.md",
        ],
    );
    std::fs::write(root.join(".ignore"), "kept.txt\n").unwrap();
    write_ignore_rules(root);
    link_files_and_folders(root);
    command(root, &["config", "core.excludesFile", "shared-excludes"]).await;
    nested_repository(root, "modules/library").await;
    command(
        root,
        &[
            "add",
            "-f",
            "deleted.txt",
            "tracked-ignored.txt",
            "modules/library",
        ],
    )
    .await;
    std::fs::remove_file(root.join("deleted.txt")).unwrap();
    std::fs::create_dir(root.join("orphan")).unwrap();
    std::fs::write(root.join("orphan/.git"), "gitdir: /missing/metadata\n").unwrap();
    write_files(root, &["orphan/checkout.txt"]);
    assert_lists_match_git(&repo).await;
    nested_repository(root, "vendor/separate").await;
    repo.file_index.mark_stale_all();
    let refresh = Refresh::claim(&repo, true).unwrap();
    refresh.run().await.unwrap();
    let listed = listed_by_search(&repo, true).await;
    assert!(!listed.iter().any(|path| path.starts_with("vendor/")));
}

#[tokio::test]
async fn a_linked_worktree_lists_its_own_files_with_the_shared_rules() {
    let (dir, repo) = fixture().await;
    base(&repo).await;
    std::fs::write(dir.path().join(".git/info/exclude"), "/private/\n").unwrap();
    let holder = tempfile::tempdir().unwrap();
    let linked = holder.path().join("linked");
    let linked_path = linked.to_str().unwrap();
    command(dir.path(), &["worktree", "add", "--detach", linked_path]).await;
    write_files(&linked, &["private/notes.txt", "added.txt"]);
    let registry = Registry::default();
    let info = registry.open(linked_path).await.unwrap();
    let worktree = registry.get(&info.id).await.unwrap();
    assert_lists_match_git(&worktree).await;
    assert_eq!(
        listed_by_search(&worktree, false).await,
        ["added.txt", "file.txt"]
    );
}

#[tokio::test]
async fn an_ignored_case_difference_does_not_list_a_file_twice() {
    let (dir, repo) = fixture().await;
    write_files(dir.path(), &["Folder/File.txt"]);
    command(dir.path(), &["config", "core.ignoreCase", "true"]).await;
    command(dir.path(), &["add", "."]).await;
    std::fs::rename(dir.path().join("Folder"), dir.path().join("moving")).unwrap();
    std::fs::rename(dir.path().join("moving"), dir.path().join("folder")).unwrap();
    assert_eq!(paths(&repo, "file").await, ["Folder/File.txt"]);
}
