//! Известные имена схем (`FileProtocols` Java-оригинала и `find`).

/// Локальные файлы и локально смонтированные ФС.
pub const FILE: &str = "file";
/// `FTP`.
pub const FTP: &str = "ftp";
/// `HTTP`.
pub const HTTP: &str = "http";
/// Hadoop `HDFS`.
pub const HDFS: &str = "hdfs";
/// `HTTPS`.
pub const HTTPS: &str = "https";
/// `NFS`.
pub const NFS: &str = "nfs";
/// Amazon `S3` и совместимые серверы.
pub const S3: &str = "s3";
/// `SFTP`.
pub const SFTP: &str = "sftp";
/// `SMB`/`CIFS`.
pub const SMB: &str = "smb";
/// `WebDAV` поверх `HTTP`.
pub const WEBDAV: &str = "webdav";
/// `WebDAV` поверх `HTTPS`.
pub const WEBDAVS: &str = "webdavs";
/// `vSphere`.
pub const VSPHERE: &str = "vsphere";
/// Схема поиска (`SearchFile.SCHEMA`).
pub const FIND: &str = "find";
