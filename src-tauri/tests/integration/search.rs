use super::support::{
    command, counted, fixture, stop_tracing_git_events, trace_file, trace_git_events,
};
use gitviewer_lib::{
    error::Result,
    repo::{Repo, Repository},
    search::{self, DEFAULT_LIMIT, FileMatch, FileSearch, FileSearchResult, MAX_LIMIT, SUPERSEDED},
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
async fn the_index_is_reused_until_it_is_marked_stale() {
    let (dir, repo) = fixture().await;
    std::fs::write(dir.path().join(".gitignore"), "ignored/\n").unwrap();
    write_files(dir.path(), &["kept.txt", "ignored/secret.txt"]);
    let with_ignored = FileSearch {
        query: "secret",
        ignored: true,
        limit: None,
    };
    let trace = trace_file(&dir, "search");
    trace_git_events(&trace);
    let first_search = counted(&trace, search::files(&repo, tracked("kept"))).await;
    let repeated = counted(&trace, search::files(&repo, tracked("txt"))).await;
    assert_eq!((first_search, repeated), (1, 0));
    assert_eq!(paths(&repo, "secret").await, Vec::<String>::new());
    let ignored = search::files(&repo, with_ignored).await.unwrap();
    assert_eq!(ignored.matches[0].path, "ignored/secret.txt");
    repo.file_index.mark_stale_ignored();
    let tracked_after_ignored = counted(&trace, search::files(&repo, tracked("kept"))).await;
    let ignored_after_ignored = counted(&trace, search::files(&repo, with_ignored)).await;
    assert_eq!((tracked_after_ignored, ignored_after_ignored), (0, 1));
    write_files(dir.path(), &["added.txt"]);
    repo.file_index.mark_stale_all();
    let rebuilt = counted(&trace, search::files(&repo, tracked("added"))).await;
    stop_tracing_git_events();
    assert_eq!(rebuilt, 1);
    assert_eq!(paths(&repo, "added").await, ["added.txt"]);
}

#[tokio::test]
async fn a_failed_listing_is_retried_by_the_next_search() {
    let (dir, repo) = fixture().await;
    write_files(dir.path(), &["kept.txt"]);
    let metadata = dir.path().join(".git");
    let hidden = dir.path().join("hidden-git");
    std::fs::rename(&metadata, &hidden).unwrap();
    assert!(search::files(&repo, tracked("kept")).await.is_err());
    std::fs::rename(&hidden, &metadata).unwrap();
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
