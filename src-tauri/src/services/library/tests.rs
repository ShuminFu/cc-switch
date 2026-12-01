//! AG-06 / AG-07: golden files per app, byte-for-byte round trips and
//! ownership (only files CC Switch wrote are removed).

use serial_test::serial;

use super::*;
use crate::test_support::TestHome;

const COMMAND: &str = "---\ndescription: Review the staged diff\nargument-hint: [focus]\nallowed-tools: Bash(git diff:*)\nmodel: sonnet\n---\nReview the staged changes with a focus on $ARGUMENTS.\nQuote \"exact\" lines and keep C:\\paths intact.\n";

const GOLDEN_CODEX: &str = "---\ndescription: Review the staged diff\nargument-hint: [focus]\n---\nReview the staged changes with a focus on $ARGUMENTS.\nQuote \"exact\" lines and keep C:\\paths intact.\n";

const GOLDEN_GEMINI: &str = "description = \"Review the staged diff\"\nprompt = \"\"\"\nReview the staged changes with a focus on {{args}}.\nQuote \"exact\" lines and keep C:\\\\paths intact.\n\"\"\"\n";

const CLAUDE_AGENT: &str = "---\nname: reviewer\ndescription: Reviews code for bugs\ntools: Read, Grep, Glob\nmodel: sonnet\ncolor: blue\n---\nYou are a careful reviewer.\n";

const GOLDEN_OPENCODE: &str =
    "---\ndescription: Reviews code for bugs\nmode: subagent\n---\nYou are a careful reviewer.\n";

const OPENCODE_AGENT: &str = "---\ndescription: Writes docs\nmode: subagent\nmodel: anthropic/claude-sonnet-4\ntools:\n  write: true\n  bash: false\n---\nWrite documentation.\n";

fn db() -> Database {
    Database::memory().unwrap()
}

fn new_item(name: &str, content: &str) -> LibraryItem {
    LibraryItem {
        id: String::new(),
        name: name.into(),
        content: content.into(),
        apps: Vec::new(),
        created_at: None,
        updated_at: None,
    }
}

#[test]
fn command_renders_golden_files_for_three_apps() {
    let kind = LibraryKind::Command;
    assert_eq!(
        render::render(kind, &AppType::Claude, "review", COMMAND).unwrap(),
        COMMAND
    );
    assert_eq!(
        render::render(kind, &AppType::Codex, "review", COMMAND).unwrap(),
        GOLDEN_CODEX
    );
    let gemini = render::render(kind, &AppType::Gemini, "review", COMMAND).unwrap();
    assert_eq!(gemini, GOLDEN_GEMINI);
    // Valid TOML with the prompt Gemini CLI expects.
    let parsed: toml::Table = toml::from_str(&gemini).unwrap();
    assert_eq!(
        parsed["description"].as_str(),
        Some("Review the staged diff")
    );
    assert!(parsed["prompt"]
        .as_str()
        .unwrap()
        .contains("focus on {{args}}."));
    // And it imports back to the same prompt.
    let back = render::markdown_from_gemini(&gemini).unwrap();
    assert!(back.contains("focus on $ARGUMENTS."));
    assert_eq!(
        render::file_name(kind, &AppType::Gemini, "review"),
        "review.toml"
    );
}

#[test]
fn gemini_prompt_with_quotes_and_backslashes_round_trips() {
    for body in [
        "ends with a quote\"",
        "two quotes \"\"",
        "triple \"\"\" inside",
        "back\\slash\\",
        "\nleading newline",
    ] {
        let toml_text = render::render(LibraryKind::Command, &AppType::Gemini, "x", body).unwrap();
        let parsed: toml::Table = toml::from_str(&toml_text).unwrap();
        assert_eq!(parsed["prompt"].as_str(), Some(body), "{toml_text}");
    }
}

#[test]
fn agent_renders_for_claude_and_opencode() {
    let kind = LibraryKind::Agent;
    assert_eq!(
        render::render(kind, &AppType::Claude, "reviewer", CLAUDE_AGENT).unwrap(),
        CLAUDE_AGENT
    );
    assert_eq!(
        render::render(kind, &AppType::OpenCode, "reviewer", CLAUDE_AGENT).unwrap(),
        GOLDEN_OPENCODE
    );
    // An OpenCode-format agent renders to itself.
    assert_eq!(
        render::render(kind, &AppType::OpenCode, "docs", OPENCODE_AGENT).unwrap(),
        OPENCODE_AGENT
    );
    // No front matter: a minimal one is added.
    assert_eq!(
        render::render(kind, &AppType::OpenCode, "plain", "Just a prompt.\n").unwrap(),
        "---\ndescription: \"plain\"\nmode: subagent\n---\nJust a prompt.\n"
    );
    assert!(render::render(kind, &AppType::Codex, "x", "y").is_err());
}

#[test]
#[serial]
fn command_enabled_for_three_apps_writes_three_files_and_disable_removes_only_owned() {
    let home = TestHome::new();
    let db = db();
    let kind = LibraryKind::Command;
    let item = upsert(&db, kind, new_item("review", COMMAND)).unwrap();
    for app in [AppType::Claude, AppType::Codex, AppType::Gemini] {
        set_enabled(&db, kind, &item.id, &app, true).unwrap();
    }
    let claude = home.path().join(".claude/commands/review.md");
    let codex = home.path().join(".codex/prompts/review.md");
    let gemini = home.path().join(".gemini/commands/review.toml");
    assert_eq!(std::fs::read_to_string(&claude).unwrap(), COMMAND);
    assert_eq!(std::fs::read_to_string(&codex).unwrap(), GOLDEN_CODEX);
    assert_eq!(std::fs::read_to_string(&gemini).unwrap(), GOLDEN_GEMINI);
    let stored = db.get_library_item(kind, &item.id).unwrap().unwrap();
    assert_eq!(stored.apps.len(), 3);

    // A user's own command next to ours is never touched.
    let own = home.path().join(".claude/commands/mine.md");
    std::fs::write(&own, "my command").unwrap();
    // A file the user edited after we wrote it is kept on disable.
    std::fs::write(&codex, "edited by hand").unwrap();
    for app in [AppType::Claude, AppType::Codex, AppType::Gemini] {
        set_enabled(&db, kind, &item.id, &app, false).unwrap();
    }
    assert!(!claude.exists());
    assert!(!gemini.exists());
    assert_eq!(std::fs::read_to_string(&codex).unwrap(), "edited by hand");
    assert_eq!(std::fs::read_to_string(&own).unwrap(), "my command");

    // Enabling over a file CC Switch does not own is refused.
    let err = set_enabled(&db, kind, &item.id, &AppType::Codex, true).unwrap_err();
    assert!(
        err.to_string().contains("not written by CC Switch")
            || matches!(err, AppError::Localized { .. })
    );
    assert_eq!(std::fs::read_to_string(&codex).unwrap(), "edited by hand");
}

#[test]
#[serial]
fn imported_agent_round_trips_byte_for_byte() {
    let home = TestHome::new();
    let db = db();
    let kind = LibraryKind::Agent;
    let claude_dir = home.path().join(".claude/agents");
    let opencode_dir = home.path().join(".config/opencode/agents");
    std::fs::create_dir_all(&claude_dir).unwrap();
    std::fs::create_dir_all(&opencode_dir).unwrap();
    // CRLF and a missing trailing newline must survive too.
    let original = "---\r\nname: reviewer\r\ndescription: Reviews\r\n---\r\nBe careful.";
    std::fs::write(claude_dir.join("reviewer.md"), original).unwrap();
    std::fs::write(opencode_dir.join("docs.md"), OPENCODE_AGENT).unwrap();

    let r = import_from_app(&db, kind, &AppType::Claude).unwrap();
    assert_eq!(r.imported, vec!["reviewer".to_string()]);
    let r = import_from_app(&db, kind, &AppType::OpenCode).unwrap();
    assert_eq!(r.imported, vec!["docs".to_string()]);
    // Importing again skips what is already in the library.
    let again = import_from_app(&db, kind, &AppType::Claude).unwrap();
    assert!(again.imported.is_empty());
    assert_eq!(again.skipped, vec!["reviewer".to_string()]);

    let items = db.list_library_items(kind).unwrap();
    for (name, app, path, bytes) in [
        (
            "reviewer",
            AppType::Claude,
            claude_dir.join("reviewer.md"),
            original,
        ),
        (
            "docs",
            AppType::OpenCode,
            opencode_dir.join("docs.md"),
            OPENCODE_AGENT,
        ),
    ] {
        let item = items.iter().find(|i| i.name == name).unwrap().clone();
        assert_eq!(item.apps, vec![app.as_str().to_string()]);
        // Edit without changes.
        let edited = upsert(&db, kind, item.clone()).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), bytes.as_bytes());
        set_enabled(&db, kind, &edited.id, &app, false).unwrap();
        assert!(!path.exists(), "{name} removed on disable");
        set_enabled(&db, kind, &edited.id, &app, true).unwrap();
        assert_eq!(
            std::fs::read(&path).unwrap(),
            bytes.as_bytes(),
            "{name} round-trips"
        );
    }
}

#[test]
#[serial]
fn rename_moves_files_and_versions_are_kept() {
    let home = TestHome::new();
    let db = db();
    let kind = LibraryKind::Agent;
    let item = upsert(&db, kind, new_item("a1", CLAUDE_AGENT)).unwrap();
    set_enabled(&db, kind, &item.id, &AppType::Claude, true).unwrap();
    let mut renamed = db.get_library_item(kind, &item.id).unwrap().unwrap();
    renamed.name = "a2".into();
    renamed.content = CLAUDE_AGENT.replace("careful", "strict");
    upsert(&db, kind, renamed).unwrap();
    assert!(!home.path().join(".claude/agents/a1.md").exists());
    let new_path = home.path().join(".claude/agents/a2.md");
    assert!(std::fs::read_to_string(&new_path)
        .unwrap()
        .contains("strict"));

    let versions = versions(&db, kind, &item.id).unwrap();
    assert_eq!(versions.len(), 2);
    assert_eq!(versions[1].source, "create");
    restore_version(&db, kind, &item.id, versions[1].id).unwrap();
    assert!(std::fs::read_to_string(&new_path)
        .unwrap()
        .contains("careful"));

    // Invalid names and duplicates are refused.
    assert!(upsert(&db, kind, new_item("../x", "y")).is_err());
    assert!(upsert(&db, kind, new_item("A2", "y")).is_err());

    delete(&db, kind, &item.id).unwrap();
    assert!(!new_path.exists());
    assert!(db.list_library_items(kind).unwrap().is_empty());
}

#[test]
#[serial]
fn project_install_writes_and_removes_owned_files() {
    let home = TestHome::new();
    let db = db();
    let project = home.path().join("repo");
    std::fs::create_dir_all(&project).unwrap();
    let item = upsert(&db, LibraryKind::Command, new_item("ship", COMMAND)).unwrap();
    set_in_project(
        &db,
        LibraryKind::Command,
        &item.id,
        &AppType::Gemini,
        &project,
        true,
    )
    .unwrap();
    let path = project.join(".gemini/commands/ship.toml");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), GOLDEN_GEMINI);
    assert!(
        set_in_project(
            &db,
            LibraryKind::Command,
            &item.id,
            &AppType::Codex,
            &project,
            true
        )
        .is_err(),
        "Codex has no project prompts"
    );
    set_in_project(
        &db,
        LibraryKind::Command,
        &item.id,
        &AppType::Gemini,
        &project,
        false,
    )
    .unwrap();
    assert!(!path.exists());
}
