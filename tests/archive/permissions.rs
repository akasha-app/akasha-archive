use super::fixture::*;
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
    let mut f = Fixture::new();
    let index = f.index().parent().unwrap().to_path_buf();
    for dir in [
        f.dir.path().join("akasha"),
        f.component(),
        f.root(),
        f.root().join(".akasha"),
        f.root().join(".akasha/decisions"),
        f.component().join("cache"),
        f.component().join("cache/references"),
        f.component().join("local"),
        index.parent().unwrap().to_path_buf(),
        index,
    ] {
        assert_eq!(mode(&dir), 0o700, "{}", dir.display());
    }
}

#[test]
fn a_chosen_folder_keeps_its_permissions_while_archive_data_stays_private() {
    let mut f = Fixture::new();
    let shared = f.dir.path().join("Shared");
    std::fs::create_dir(&shared).unwrap();
    set_mode(&shared, 0o755);
    let settings = format!("data = '{}'\n", shared.display());
    std::fs::write(f.component().join("config.toml"), settings).unwrap();
    f.reopen();
    f.save("k", "# Note\n\nBody.\n", json!({}));
    assert_eq!(mode(&shared), 0o755);
    assert_eq!(mode(&shared.join(".akasha")), 0o700);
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
    let (cache, local) = (f.component().join("cache"), f.component().join("local"));
    for dir in [&f.root(), &f.component(), &own, &cache, &local] {
        set_mode(dir, 0o755);
    }
    f.reopen();
    assert_eq!(mode(&own), 0o700);
    assert_eq!(mode(&f.component()), 0o700);
    assert_eq!(mode(&cache), 0o700);
    assert_eq!(mode(&local), 0o700);
    assert_eq!(mode(&f.root()), 0o755);
}
