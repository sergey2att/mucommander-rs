//! Дерево записей архива (`ArchiveEntryTree` Java-оригинала).
//!
//! Строит иерархию по плоскому списку записей: недостающие промежуточные
//! каталоги создаются автоматически, пути сравниваются без учёта одного
//! завершающего `/`. В отличие от Java-оригинала, основанного на
//! `javax.swing.tree.DefaultMutableTreeNode`, здесь собственные узлы дерева;
//! это позволяет использовать модуль в headless-сборке без Swing.

use mc_vfs::util::path_utils::path_equals;

use crate::entry::ArchiveEntry;

/// Узел дерева: запись (у корня отсутствует) и дети.
#[derive(Debug, Default)]
struct EntryNode {
    entry: Option<ArchiveEntry>,
    children: Vec<Self>,
}

/// Дерево записей архива (`ArchiveEntryTree`).
#[derive(Debug, Default)]
pub struct ArchiveEntryTree {
    root: EntryNode,
}

impl ArchiveEntryTree {
    /// Создаёт пустое дерево.
    #[must_use]
    pub const fn new() -> Self {
        Self { root: EntryNode { entry: None, children: Vec::new() } }
    }

    /// Добавляет запись в дерево, создавая промежуточные каталоги
    /// (`addArchiveEntry`).
    ///
    /// Поведение повторяет Java-оригинал: для файла на конечной глубине
    /// всегда добавляется новый лист (дубликаты путей не сливаются), для
    /// каталога существующий узел с тем же путём заменяется; промежуточные
    /// каталоги создаются с датой записи, размером 0 и `exists = true`.
    pub fn add_archive_entry(&mut self, mut entry: ArchiveEntry) {
        let entry_depth = entry.depth();
        let entry_path = entry.path().to_owned();
        let entry_date = entry.date();
        let mut slash_pos = 0_usize;
        let mut current = &mut self.root;

        for depth in 1..=entry_depth {
            let Some(entry_depth_usize) = usize::try_from(entry_depth).ok() else {
                return;
            };
            let depth_usize = usize::try_from(depth).unwrap_or(0);
            if depth == entry_depth && !entry.is_directory() {
                entry.set_exists(true);
                current.children.push(EntryNode { entry: Some(entry), children: Vec::new() });
                return;
            }

            let sub_path = if depth == entry_depth {
                entry_path.clone()
            } else {
                let rest = entry_path.get(slash_pos..).unwrap_or("");
                slash_pos += rest.find('/').map_or(0, |position| position + 1);
                entry_path.get(..slash_pos).unwrap_or("").to_owned()
            };

            let position = current.children.iter().position(|child| {
                child.entry.as_ref().is_some_and(|child_entry| {
                    path_equals(Some(child_entry.path()), Some(&sub_path), "/")
                })
            });

            if let Some(index) = position {
                if depth_usize == entry_depth_usize {
                    current.children[index].entry = Some(entry);
                    return;
                }
                current = &mut current.children[index];
            } else if depth_usize == entry_depth_usize {
                entry.set_exists(true);
                current.children.push(EntryNode { entry: Some(entry), children: Vec::new() });
                return;
            } else {
                current.children.push(EntryNode {
                    entry: Some(ArchiveEntry::new(sub_path, true, entry_date, 0, true)),
                    children: Vec::new(),
                });
                let last = current.children.len().saturating_sub(1);
                current = &mut current.children[last];
            }
        }
    }

    /// Находит запись по пути (`findEntryNode`, возвращается запись узла).
    ///
    /// Путь относительный, с разделителем `/`; завершающий `/` не различается.
    /// Для корня/пустой строки возвращает `None`.
    #[must_use]
    pub fn find_entry(&self, entry_path: &str) -> Option<&ArchiveEntry> {
        self.find_node(entry_path).and_then(|node| node.entry.as_ref())
    }

    /// Возвращает записи непосредственных детей узла с путём `entry_path`
    /// (`None`, если узел не найден). Пустая строка или `/` — корень архива.
    #[must_use]
    pub fn children_of(&self, entry_path: &str) -> Option<Vec<&ArchiveEntry>> {
        let node = self.find_node(entry_path)?;
        Some(node.children.iter().filter_map(|child| child.entry.as_ref()).collect())
    }

    fn find_node(&self, entry_path: &str) -> Option<&EntryNode> {
        let entry_depth = ArchiveEntry::get_depth(entry_path);
        let mut slash_pos = 0_usize;
        let mut current = &self.root;
        for depth in 1..=entry_depth {
            let sub_path = if depth == entry_depth {
                entry_path.to_owned()
            } else {
                let rest = entry_path.get(slash_pos..).unwrap_or("");
                slash_pos += rest.find('/').map_or(0, |position| position + 1);
                entry_path.get(..slash_pos).unwrap_or("").to_owned()
            };
            let child = current.children.iter().find(|child| {
                child.entry.as_ref().is_some_and(|child_entry| {
                    path_equals(Some(child_entry.path()), Some(&sub_path), "/")
                })
            })?;
            current = child;
        }
        Some(current)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(path: &str, directory: bool, date: i64) -> ArchiveEntry {
        ArchiveEntry::new(path, directory, date, 0, false)
    }

    fn tree_paths(tree: &ArchiveEntryTree) -> Vec<(String, bool, bool, i64)> {
        fn collect(node: &EntryNode, out: &mut Vec<(String, bool, bool, i64)>) {
            for child in &node.children {
                let Some(entry) = &child.entry else { continue };
                out.push((
                    entry.path().to_owned(),
                    entry.is_directory(),
                    entry.exists(),
                    entry.date(),
                ));
                collect(child, out);
            }
        }
        let mut out = Vec::new();
        collect(&tree.root, &mut out);
        out
    }

    #[test]
    fn new__empty__no_entries() {
        let tree = ArchiveEntryTree::new();
        assert_eq!(tree.children_of("").expect("root").len(), 0);
        assert!(tree.find_entry("a").is_none());
        assert!(tree.children_of("missing").is_none());
        assert!(tree.find_entry("").is_none());
        assert!(tree.find_entry("/").is_none());
    }

    #[test]
    fn add_archive_entry__nested_file__creates_parent_directories() {
        let mut tree = ArchiveEntryTree::new();
        tree.add_archive_entry(entry("a/b/c.txt", false, 123));
        let paths = tree_paths(&tree);
        assert_eq!(
            paths,
            vec![
                ("a/".to_owned(), true, true, 123),
                ("a/b/".to_owned(), true, true, 123),
                ("a/b/c.txt".to_owned(), false, true, 123),
            ]
        );
        assert_eq!(tree.find_entry("a").expect("a").path(), "a/");
        assert_eq!(tree.find_entry("a/b").expect("a/b").path(), "a/b/");
        assert_eq!(tree.find_entry("a/b/c.txt").expect("file").path(), "a/b/c.txt");
        assert!(tree.find_entry("missing").is_none());
        assert!(tree.find_entry("a/missing").is_none());
    }

    #[test]
    fn add_archive_entry__directory_replacement__keeps_children_and_replaces_entry() {
        let mut tree = ArchiveEntryTree::new();
        tree.add_archive_entry(entry("dir/file.txt", false, 1));
        tree.add_archive_entry(ArchiveEntry::new("dir/", true, 99, 5, true));
        let found = tree.find_entry("dir").expect("dir");
        assert_eq!(found.date(), 99);
        assert_eq!(found.size(), 5);
        assert_eq!(tree.children_of("dir").expect("children").len(), 1);
        assert_eq!(tree.find_entry("dir/file.txt").expect("file").date(), 1);
    }

    #[test]
    fn add_archive_entry__file_duplicates__become_separate_leaves() {
        let mut tree = ArchiveEntryTree::new();
        tree.add_archive_entry(entry("dup.txt", false, 1));
        tree.add_archive_entry(entry("dup.txt", false, 2));
        assert_eq!(tree.children_of("").expect("root").len(), 2);
        let times: Vec<i64> =
            tree.children_of("").expect("root").into_iter().map(ArchiveEntry::date).collect();
        assert_eq!(times, vec![1, 2]);
    }

    #[test]
    fn add_archive_entry__directory_without_existing_node__sets_exists_and_adds_leaf() {
        let mut tree = ArchiveEntryTree::new();
        tree.add_archive_entry(entry("only/", true, 7));
        let paths = tree_paths(&tree);
        assert_eq!(paths, vec![("only/".to_owned(), true, true, 7)]);
        assert!(tree.find_entry("only/").is_some());
        assert!(tree.find_entry("only").is_some());
    }

    #[test]
    fn add_archive_entry__empty_path__ignored() {
        let mut tree = ArchiveEntryTree::new();
        tree.add_archive_entry(entry("", false, 0));
        assert_eq!(tree.children_of("").expect("root").len(), 0);
    }

    #[test]
    fn children_of__root_and_nested__return_direct_children() {
        let mut tree = ArchiveEntryTree::new();
        tree.add_archive_entry(entry("dir/a.txt", false, 1));
        tree.add_archive_entry(entry("dir/sub/b.txt", false, 2));
        tree.add_archive_entry(entry("top.txt", false, 3));
        let root_names: Vec<&str> =
            tree.children_of("").expect("root").into_iter().map(ArchiveEntry::path).collect();
        assert_eq!(root_names, vec!["dir/", "top.txt"]);
        let dir_names: Vec<&str> =
            tree.children_of("dir").expect("dir").into_iter().map(ArchiveEntry::path).collect();
        assert_eq!(dir_names, vec!["dir/a.txt", "dir/sub/"]);
        let sub_names: Vec<&str> = tree
            .children_of("dir/sub/")
            .expect("sub")
            .into_iter()
            .map(ArchiveEntry::path)
            .collect();
        assert_eq!(sub_names, vec!["dir/sub/b.txt"]);
        let slash_root: Vec<&str> =
            tree.children_of("/").expect("root").into_iter().map(ArchiveEntry::path).collect();
        assert_eq!(slash_root, vec!["dir/", "top.txt"]);
    }
}
