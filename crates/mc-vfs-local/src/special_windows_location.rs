//! Особые локации Windows (`SpecialWindowsLocation` Java-оригинала):
//! «Мой компьютер», «Панель управления», «Мои документы», «Сетевое окружение»
//! и «Корзина» как `DummyFile`-заглушки с CLSID вместо пути.
//!
//! На платформах, отличных от Windows, класс бесполезен (как и в
//! Java-оригинале), но платформонезависим и покрыт тестами. В Rust нет
//! статических полей-синглтонов с ленивой инициализацией — пять констант
//! доступны методами [`SpecialWindowsLocation::control_panel`] и т. д.,
//! возвращающими новый экземпляр (CLSID-строки — константы).
//!
//! Отличия от Java-оригинала:
//!
//! - `FileFactory.getFile(FileURL)` заменён кэшированным `FileURL` схемы
//!   `file:///` (создаётся один раз через `OnceLock`);
//! - вместо наследования `DummyFile` — композиция с делегированием [`File`].

use std::io::{Read, Write};
use std::sync::OnceLock;

use mc_io::{RandomAccessRead, RandomAccessWrite};
use mc_vfs::FileError;
use mc_vfs::file::{DummyFile, File, FileHandle, FileOperation};
use mc_vfs::file_url::FileUrl;
use mc_vfs::permissions::{FilePermissions, PermissionAccess, PermissionBits, PermissionType};
use mc_vfs::scheme::SchemeRegistry;

/// Особая локация Windows (`SpecialWindowsLocation` Java-оригинала).
#[derive(Debug)]
pub struct SpecialWindowsLocation {
    dummy: DummyFile,
    clsid: String,
}

impl SpecialWindowsLocation {
    /// CLSID панели управления (`CONTROL_PANEL`).
    pub const CONTROL_PANEL_CLSID: &'static str =
        "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}\\::{21EC2020-3AEA-1069-A2DD-08002B30309D}";
    /// CLSID «Мой компьютер» (`MY_COMPUTER`).
    pub const MY_COMPUTER_CLSID: &'static str = "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}";
    /// CLSID «Мои документы» (`MY_DOCUMENTS`).
    pub const MY_DOCUMENTS_CLSID: &'static str = "::{450D8FBA-AD25-11D0-98A8-0800361B1103}";
    /// CLSID «Сетевое окружение» (`NETWORK_NEIGHBORHOOD`).
    pub const NETWORK_NEIGHBORHOOD_CLSID: &'static str = "::{208D2C60-3AEA-1069-A2D7-08002B30309D}";
    /// CLSID «Корзина» (`RECYCLE_BIN`).
    pub const RECYCLE_BIN_CLSID: &'static str = "::{645FF040-5081-101B-9F08-00AA002F954E}";

    /// Создаёт особую локацию с указанным CLSID (`new SpecialWindowsLocation(clsid)`).
    #[must_use]
    pub fn new(clsid: &str) -> Self {
        let url = empty_file_url().clone();
        Self { dummy: DummyFile::new(url), clsid: clsid.to_owned() }
    }

    /// Панель управления (`CONTROL_PANEL`).
    #[must_use]
    pub fn control_panel() -> Self {
        Self::new(Self::CONTROL_PANEL_CLSID)
    }

    /// «Мой компьютер» (`MY_COMPUTER`).
    #[must_use]
    pub fn my_computer() -> Self {
        Self::new(Self::MY_COMPUTER_CLSID)
    }

    /// «Мои документы» (`MY_DOCUMENTS`).
    #[must_use]
    pub fn my_documents() -> Self {
        Self::new(Self::MY_DOCUMENTS_CLSID)
    }

    /// «Сетевое окружение» (`NETWORK_NEIGHBORHOOD`).
    #[must_use]
    pub fn network_neighborhood() -> Self {
        Self::new(Self::NETWORK_NEIGHBORHOOD_CLSID)
    }

    /// «Корзина» (`RECYCLE_BIN`).
    #[must_use]
    pub fn recycle_bin() -> Self {
        Self::new(Self::RECYCLE_BIN_CLSID)
    }

    /// CLSID локации (`SpecialWindowsLocation.clsid`).
    #[must_use]
    pub fn clsid(&self) -> &str {
        &self.clsid
    }
}

fn empty_file_url() -> &'static FileUrl {
    static URL: OnceLock<FileUrl> = OnceLock::new();
    URL.get_or_init(|| {
        let registry = SchemeRegistry::with_builtin_handlers("");
        let mut url = FileUrl::with_handler(registry.handler_for(mc_vfs::protocol::FILE));
        url.set_scheme(mc_vfs::protocol::FILE);
        url.set_host(Some(mc_vfs::LOCALHOST));
        url.set_path("/");
        url
    })
}

impl File for SpecialWindowsLocation {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn url(&self) -> &FileUrl {
        self.dummy.url()
    }

    fn resolve_url(&self, url: FileUrl) -> Result<FileHandle, FileError> {
        self.dummy.resolve_url(url)
    }

    fn resolve_canonical(&self, canonical_location: &str) -> Result<FileHandle, FileError> {
        self.dummy.resolve_canonical(canonical_location)
    }

    fn name(&self) -> &str {
        &self.clsid
    }

    fn absolute_path(&self) -> String {
        self.clsid.clone()
    }

    fn is_directory(&self) -> bool {
        true
    }

    fn is_file_operation_supported(&self, operation: FileOperation) -> bool {
        self.dummy.is_file_operation_supported(operation)
    }

    fn date(&self) -> i64 {
        self.dummy.date()
    }

    fn change_date(&self, last_modified_ms: i64) -> Result<(), FileError> {
        self.dummy.change_date(last_modified_ms)
    }

    fn size(&self) -> i64 {
        self.dummy.size()
    }

    fn parent(&self) -> Option<FileHandle> {
        self.dummy.parent()
    }

    fn set_parent(&self, parent: Option<FileHandle>) {
        self.dummy.set_parent(parent);
    }

    fn exists(&self) -> bool {
        self.dummy.exists()
    }

    fn owner(&self) -> Option<&str> {
        self.dummy.owner()
    }

    fn can_get_owner(&self) -> bool {
        self.dummy.can_get_owner()
    }

    fn group(&self) -> Option<&str> {
        self.dummy.group()
    }

    fn can_get_group(&self) -> bool {
        self.dummy.can_get_group()
    }

    fn permissions(&self) -> &dyn FilePermissions {
        self.dummy.permissions()
    }

    fn changeable_permissions(&self) -> &dyn PermissionBits {
        self.dummy.changeable_permissions()
    }

    fn change_permission(
        &self,
        access: PermissionAccess,
        permission: PermissionType,
        enabled: bool,
    ) -> Result<(), FileError> {
        self.dummy.change_permission(access, permission, enabled)
    }

    fn is_archive(&self) -> bool {
        self.dummy.is_archive()
    }

    fn is_symlink(&self) -> bool {
        self.dummy.is_symlink()
    }

    fn is_system(&self) -> bool {
        self.dummy.is_system()
    }

    fn children(&self) -> Result<Vec<FileHandle>, FileError> {
        self.dummy.children()
    }

    fn mkdir(&self) -> Result<(), FileError> {
        self.dummy.mkdir()
    }

    fn input_stream(&self) -> Result<Box<dyn Read + Send>, FileError> {
        self.dummy.input_stream()
    }

    fn output_stream(&self) -> Result<Box<dyn Write + Send>, FileError> {
        self.dummy.output_stream()
    }

    fn append_output_stream(&self) -> Result<Box<dyn Write + Send>, FileError> {
        self.dummy.append_output_stream()
    }

    fn random_access_input_stream(&self) -> Result<Box<dyn RandomAccessRead + Send>, FileError> {
        self.dummy.random_access_input_stream()
    }

    fn random_access_output_stream(&self) -> Result<Box<dyn RandomAccessWrite + Send>, FileError> {
        self.dummy.random_access_output_stream()
    }

    fn delete(&self) -> Result<(), FileError> {
        self.dummy.delete()
    }

    fn rename_to(&self, dest: &FileHandle) -> Result<(), FileError> {
        self.dummy.rename_to(dest)
    }

    fn copy_remotely_to(&self, dest: &FileHandle) -> Result<(), FileError> {
        self.dummy.copy_remotely_to(dest)
    }

    fn free_space(&self) -> Result<i64, FileError> {
        self.dummy.free_space()
    }

    fn total_space(&self) -> Result<i64, FileError> {
        self.dummy.total_space()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_vfs::protocol;
    use std::sync::Arc;

    #[test]
    fn constants__new__expose_java_clsids() {
        let cases = [
            (SpecialWindowsLocation::control_panel(), SpecialWindowsLocation::CONTROL_PANEL_CLSID),
            (SpecialWindowsLocation::my_computer(), SpecialWindowsLocation::MY_COMPUTER_CLSID),
            (SpecialWindowsLocation::my_documents(), SpecialWindowsLocation::MY_DOCUMENTS_CLSID),
            (
                SpecialWindowsLocation::network_neighborhood(),
                SpecialWindowsLocation::NETWORK_NEIGHBORHOOD_CLSID,
            ),
            (SpecialWindowsLocation::recycle_bin(), SpecialWindowsLocation::RECYCLE_BIN_CLSID),
        ];
        for (location, clsid) in cases {
            assert_eq!(location.clsid(), clsid);
            assert_eq!(location.name(), clsid);
            assert_eq!(location.absolute_path(), clsid);
            assert!(location.is_directory());
            assert_eq!(location.url().scheme(), protocol::FILE);
            assert_eq!(location.url().path(), "/");
        }
    }

    #[test]
    fn delegated_dummy_methods__return_defaults_and_unsupported_errors() {
        let location = SpecialWindowsLocation::my_computer();
        assert!(!location.exists());
        assert_eq!(location.size(), -1);
        assert_eq!(location.date(), 0);
        assert_eq!(location.owner(), None);
        assert!(!location.can_get_owner());
        assert_eq!(location.group(), None);
        assert!(!location.can_get_group());
        assert!(!location.is_archive());
        assert!(!location.is_symlink());
        assert!(!location.is_system());
        assert_eq!(location.permissions().mask().int_value(), 0);
        assert_eq!(location.changeable_permissions().int_value(), 0);
        assert!(!location.is_file_operation_supported(FileOperation::ReadFile));
        assert!(location.parent().is_none());
        location.set_parent(None);

        assert!(matches!(location.change_date(1).err(), Some(FileError::UnsupportedOperation(_))));
        assert!(matches!(
            location.change_permission(PermissionAccess::User, PermissionType::Read, true).err(),
            Some(FileError::UnsupportedOperation(_))
        ));
        assert!(matches!(location.children().err(), Some(FileError::UnsupportedOperation(_))));
        assert!(matches!(location.mkdir().err(), Some(FileError::UnsupportedOperation(_))));
        assert!(matches!(location.input_stream().err(), Some(FileError::UnsupportedOperation(_))));
        assert!(matches!(location.output_stream().err(), Some(FileError::UnsupportedOperation(_))));
        assert!(matches!(
            location.append_output_stream().err(),
            Some(FileError::UnsupportedOperation(_))
        ));
        assert!(matches!(
            location.random_access_input_stream().err(),
            Some(FileError::UnsupportedOperation(_))
        ));
        assert!(matches!(
            location.random_access_output_stream().err(),
            Some(FileError::UnsupportedOperation(_))
        ));
        assert!(matches!(location.delete().err(), Some(FileError::UnsupportedOperation(_))));
        let dest = FileHandle::new(Arc::new(SpecialWindowsLocation::recycle_bin()));
        assert!(matches!(
            location.rename_to(&dest).err(),
            Some(FileError::UnsupportedOperation(_))
        ));
        assert!(matches!(
            location.copy_remotely_to(&dest).err(),
            Some(FileError::UnsupportedOperation(_))
        ));
        assert!(matches!(location.free_space().err(), Some(FileError::UnsupportedOperation(_))));
        assert!(matches!(location.total_space().err(), Some(FileError::UnsupportedOperation(_))));
    }

    #[test]
    fn resolve_methods__delegate_to_dummy_file() {
        let location = SpecialWindowsLocation::new("::{test}");
        let url = location.url().clone();
        let resolved = location.resolve_url(url.clone()).expect("resolve");
        assert_eq!(resolved.url(), &url);
        let canonical = location.resolve_canonical("file:///tmp/x").expect("canonical");
        assert_eq!(canonical.url().scheme(), protocol::FILE);
        assert_eq!(
            location
                .as_any()
                .downcast_ref::<SpecialWindowsLocation>()
                .map(SpecialWindowsLocation::clsid),
            Some("::{test}")
        );
    }
}
