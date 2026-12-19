use super::fixture::*;
use akasha_archive::{Archive, Paths};
use serde_json::json;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

fn mode(path: &Path) -> u32 {
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}

fn set_mode(path: &Path, mode: u32) {
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

#[test]
fn directories_archive_creates_for_its_data_are_private_to_the_user() {
    let f = Fixture::new();
    let index = Fixture::paths_in(f.dir.path()).index_dir();
    for dir in [
        f.dir.path().join("data"),
        f.root(),
        f.root().join(".akasha"),
        f.root().join(".akasha/decisions"),
        f.dir.path().join("data/archive-state"),
        index.parent().unwrap().to_path_buf(),
        index,
    ] {
        assert_eq!(mode(&dir), 0o700, "{}", dir.display());
    }
}

#[test]
fn a_chosen_archive_directory_that_does_not_exist_is_created_private() {
    let dir = tempfile::tempdir().unwrap();
    let chosen = dir.path().join("Writing");
    Archive::open(Paths::new(dir.path().join("data"), &chosen)).unwrap();
    assert_eq!(mode(&chosen), 0o700);
}

#[test]
fn an_existing_shared_folder_keeps_its_permissions_while_archive_data_stays_private() {
    let dir = tempfile::tempdir().unwrap();
    let shared = dir.path().join("Shared");
    std::fs::create_dir(&shared).unwrap();
    set_mode(&shared, 0o755);
    let paths = Paths::new(dir.path().join("data"), &shared);
    let index = paths.index_dir();
    let mut archive = Archive::open(paths).unwrap();
    archive.handle("save", json!({ "key": "k", "text": "# Note\n\nBody.\n" }));
    assert_eq!(mode(&shared), 0o755);
    assert_eq!(mode(&shared.join(".akasha")), 0o700);
    assert_eq!(mode(&index), 0o700);
}

#[test]
fn folders_for_documents_follow_the_users_default_permissions() {
    let mut f = Fixture::new();
    let usual = f.dir.path().join("usual");
    std::fs::create_dir(&usual).unwrap();
    f.save("k", "# Note\n\nBody.\n", json!({}));
    assert_eq!(mode(&f.root().join("Inbox")), mode(&usual));
}

#[test]
fn opening_an_archive_left_open_closes_its_own_data_but_not_the_archive_directory() {
    let mut f = Fixture::new();
    let own = f.root().join(".akasha");
    let indexes = f.dir.path().join("data/archive-index");
    let states = f.dir.path().join("data/archive-state");
    for dir in [&f.root(), &own, &indexes, &states] {
        set_mode(dir, 0o755);
    }
    f.reopen();
    assert_eq!(mode(&own), 0o700);
    assert_eq!(mode(&indexes), 0o700);
    assert_eq!(mode(&states), 0o700);
    assert_eq!(mode(&f.root()), 0o755);
}
