//! Golden-фикстура этапа 4.7 (`docs/fixtures/filters/results.tsv`): 28 кейсов
//! Java-фильтров `com.mucommander.commons.file.filter` на дереве
//! `docs/fixtures/listing/tree.tsv`.
#![cfg(unix)]
#![forbid(unsafe_code)]
// R3: имена тестов вида `метод__условие__ожидание` (не snake_case).
#![allow(non_snake_case)]
// R4: тестовый крейт — expect() допустим.
#![allow(clippy::expect_used)]

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::sync::Arc;

use mc_filter::{
    AndFilter, AttributeFilter, Criterion, FileAttribute, FileFilter, OrFilter, StringFilter,
};
use mc_testkit::{TempDir, fixture_path};
use mc_vfs::FileHandle;
use mc_vfs::file::java_string_compare;
use mc_vfs_local::LocalFile;

fn fixture_rows(relative: &str) -> Vec<String> {
    let text = fs::read_to_string(fixture_path(relative)).expect("read fixture");
    text.lines().filter(|line| !line.starts_with('#')).map(str::to_owned).collect()
}

fn build_tree(root: &Path) {
    let rows = fixture_rows("listing/tree.tsv");
    let entries: Vec<Vec<&str>> =
        rows.iter().skip(1).map(|line| line.split('\t').collect()).collect();
    for cols in &entries {
        assert_eq!(cols.len(), 5, "tree row: {cols:?}");
        if cols[1] == "dir" {
            fs::create_dir_all(root.join(cols[0])).expect("create dir");
        }
    }
    for cols in &entries {
        if cols[1] == "file" {
            fs::write(root.join(cols[0]), b"").expect("write file");
        }
    }
    for cols in &entries {
        if cols[1] == "symlink" {
            symlink(cols[4], root.join(cols[0])).expect("create symlink");
        }
    }
}

fn local_handle(path: &Path) -> FileHandle {
    let location = path.to_str().expect("utf8 path");
    FileHandle::new(Arc::new(LocalFile::from_absolute_location(location).expect("local file")))
}

fn boxed_string(filter: StringFilter) -> Box<dyn FileFilter> {
    Box::new(filter)
}

fn filters(root: &Path) -> BTreeMap<&'static str, Box<dyn FileFilter>> {
    let root_path = root.to_str().expect("utf8 root");
    let mut cases: BTreeMap<&'static str, Box<dyn FileFilter>> = BTreeMap::new();
    cases.insert(
        "ext_txt_ci",
        boxed_string(StringFilter::extension(Criterion::Name, &[".txt"], false, false)),
    );
    cases.insert(
        "ext_txt_cs",
        boxed_string(StringFilter::extension(Criterion::Name, &[".txt"], true, false)),
    );
    cases.insert(
        "ext_txt_zip_ci",
        boxed_string(StringFilter::extension(Criterion::Name, &[".txt", ".zip"], false, false)),
    );
    cases.insert(
        "ext_zip_inverted",
        boxed_string(StringFilter::extension(Criterion::Name, &[".zip"], false, true)),
    );
    cases.insert(
        "starts_run_ci",
        boxed_string(StringFilter::starts_with(Criterion::Name, "run", false, false)),
    );
    cases.insert(
        "starts_read_cs",
        boxed_string(StringFilter::starts_with(Criterion::Name, "Read", true, false)),
    );
    cases.insert(
        "starts_readme_inverted",
        boxed_string(StringFilter::starts_with(Criterion::Name, "readme", false, true)),
    );
    cases.insert(
        "ends_txt_ci",
        boxed_string(StringFilter::ends_with(Criterion::Name, ".TXT", false, false)),
    );
    cases.insert(
        "ends_txt_cs",
        boxed_string(StringFilter::ends_with(Criterion::Name, ".TXT", true, false)),
    );
    cases.insert(
        "contains_ote_ci",
        boxed_string(StringFilter::contains(Criterion::Name, "OTE", false, false)),
    );
    cases.insert(
        "contains_Read_cs",
        boxed_string(StringFilter::contains(Criterion::Name, "Read", true, false)),
    );
    cases.insert(
        "equals_notes_cs",
        boxed_string(StringFilter::equals(Criterion::Name, "notes.md", true, false)),
    );
    cases.insert(
        "equals_readme_ci",
        boxed_string(StringFilter::equals(Criterion::Name, "readme.txt", false, false)),
    );
    cases.insert(
        "equals_notes_inverted",
        boxed_string(StringFilter::equals(Criterion::Name, "notes.md", true, true)),
    );
    cases.insert(
        "regexp_txt_md_ci",
        boxed_string(
            StringFilter::regex(Criterion::Name, r".*\.(txt|md)", false, false).expect("regex"),
        ),
    );
    cases.insert(
        "regexp_lower_txt_cs",
        boxed_string(
            StringFilter::regex(Criterion::Name, r"[a-z]+\.txt", true, false).expect("regex"),
        ),
    );
    cases.insert("attr_directory", Box::new(AttributeFilter::new(FileAttribute::Directory, false)));
    cases.insert("attr_file", Box::new(AttributeFilter::new(FileAttribute::File, false)));
    cases.insert("attr_symlink", Box::new(AttributeFilter::new(FileAttribute::Symlink, false)));
    cases.insert("attr_hidden", Box::new(AttributeFilter::new(FileAttribute::Hidden, false)));
    cases.insert(
        "and_txt_file",
        Box::new(AndFilter::new(vec![
            boxed_string(StringFilter::extension(Criterion::Name, &[".txt"], false, false)),
            Box::new(AttributeFilter::new(FileAttribute::File, false)),
        ])),
    );
    cases.insert(
        "and_txt_not_hidden",
        Box::new(AndFilter::new(vec![
            boxed_string(StringFilter::extension(Criterion::Name, &[".txt"], false, false)),
            Box::new(AttributeFilter::new(FileAttribute::Hidden, true)),
        ])),
    );
    cases.insert(
        "or_sh_md",
        Box::new(OrFilter::new(vec![
            boxed_string(StringFilter::extension(Criterion::Name, &[".sh"], false, false)),
            boxed_string(StringFilter::extension(Criterion::Name, &[".md"], false, false)),
        ])),
    );
    cases.insert(
        "path_starts_sub",
        boxed_string(StringFilter::starts_with(
            Criterion::Path,
            &format!("{root_path}/sub"),
            true,
            false,
        )),
    );
    cases.insert(
        "path_equals_notes",
        boxed_string(StringFilter::equals(
            Criterion::Path,
            &format!("{root_path}/notes.md"),
            true,
            false,
        )),
    );
    cases.insert(
        "path_ends_txt_cs",
        boxed_string(StringFilter::ends_with(Criterion::Path, ".txt", true, false)),
    );
    cases.insert(
        "path_contains_subdir",
        boxed_string(StringFilter::contains(Criterion::Path, "/subdir/", true, false)),
    );
    cases.insert(
        "path_regexp_notes",
        boxed_string(
            StringFilter::regex(Criterion::Path, r".*/notes\.md", true, false).expect("regex"),
        ),
    );
    cases
}

#[test]
fn filter_fixture__java_results__match() {
    let dir = TempDir::new("filter-fixture").expect("temp dir");
    let root = dir.path().join("root");
    fs::create_dir(&root).expect("create root");
    build_tree(&root);

    let handle = local_handle(&root);
    let mut children = handle.children().expect("list children");
    children.sort_by(|left, right| java_string_compare(left.name(), right.name()));

    let cases = filters(&root);
    let rows = fixture_rows("filters/results.tsv");
    let mut seen = 0;
    for line in &rows {
        let cols: Vec<&str> = line.split('\t').collect();
        assert_eq!(cols.len(), 3, "fixture row: {line}");
        let case_id = cols[0];
        let filter = cases.get(case_id).expect("known case id");
        let accepted = filter.filter_files(&children);
        let names = if accepted.is_empty() {
            "-".to_owned()
        } else {
            accepted.iter().map(|file| file.name()).collect::<Vec<_>>().join("|")
        };
        assert_eq!(names, cols[2], "case {case_id} ({})", cols[1]);
        seen += 1;
    }
    assert_eq!(seen, cases.len());
}
