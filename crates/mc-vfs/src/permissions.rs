//! Модель прав файла: `PermissionBits`, `FilePermissions`, `PermissionType`,
//! `PermissionAccess`, `GroupedPermissionBits` и `SimpleFilePermissions`.
//!
//! Права представлены UNIX-подобным 9-битным целым: три типа доступа
//! (`Execute`/`Write`/`Read`, значения 1/2/4) сдвинуты на `3 * access`
//! (`Other`/`Group`/`User`, значения 0/1/2). Маска (`FilePermissions::mask`)
//! сообщает, какие биты значимы: например, локальная ФС на Unix отдаёт только
//! пользовательские биты (маска `0700`), а Windows — только бит записи
//! (`0200`, read-only при снятом бите).
//!
//! Отличия от Java-оригинала:
//!
//! - `IndividualPermissionBits` не является отдельным базовым классом:
//!   реализация `getIntValue()` через 9 вызовов `getBitValue()` перенесена в
//!   метод по умолчанию [`PermissionBits::int_value`], а `GroupedPermissionBits`
//!   его переопределяет;
//! - константы [`FULL_PERMISSION_BITS`]/[`EMPTY_PERMISSION_BITS`] и
//!   [`EMPTY_FILE_PERMISSIONS`]/[`DEFAULT_FILE_PERMISSIONS`]/
//!   [`DEFAULT_DIRECTORY_PERMISSIONS`] — статические значения, а не поля
//!   интерфейса.

use std::fmt;

/// Тип доступа (`PermissionAccess` Java-оригинала).
///
/// Значение — сдвиг в 3-битных группах UNIX-режима.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PermissionAccess {
    /// Доступ остальных (`OTHER`, сдвиг 0).
    Other,
    /// Доступ группы (`GROUP`, сдвиг 1).
    Group,
    /// Доступ владельца (`USER`, сдвиг 2).
    User,
}

impl PermissionAccess {
    /// Все значения в порядке объявления Java-перечисления
    /// (`PermissionAccess.values()`): `Other`, `Group`, `User`.
    #[must_use]
    pub const fn values() -> [Self; 3] {
        [Self::Other, Self::Group, Self::User]
    }

    /// Значения в обратном порядке (`PermissionAccess.reverseValues()`):
    /// `User`, `Group`, `Other`.
    #[must_use]
    pub const fn reverse_values() -> [Self; 3] {
        [Self::User, Self::Group, Self::Other]
    }

    /// Числовой сдвиг (`PermissionAccess.toInt()`): 0, 1 или 2.
    #[must_use]
    pub const fn as_int(self) -> i32 {
        match self {
            Self::Other => 0,
            Self::Group => 1,
            Self::User => 2,
        }
    }
}

/// Тип разрешения (`PermissionType` Java-оригинала).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PermissionType {
    /// Право исполнения (`EXECUTE`, 1).
    Execute,
    /// Право записи (`WRITE`, 2).
    Write,
    /// Право чтения (`READ`, 4).
    Read,
}

impl PermissionType {
    /// Все значения в порядке объявления Java-перечисления
    /// (`PermissionType.values()`): `Execute`, `Write`, `Read`.
    #[must_use]
    pub const fn values() -> [Self; 3] {
        [Self::Execute, Self::Write, Self::Read]
    }

    /// Значения в обратном порядке (`PermissionType.reverseValues()`):
    /// `Read`, `Write`, `Execute`.
    #[must_use]
    pub const fn reverse_values() -> [Self; 3] {
        [Self::Read, Self::Write, Self::Execute]
    }

    /// Числовое значение бита (`PermissionType.toInt()`): 1, 2 или 4.
    #[must_use]
    pub const fn as_int(self) -> i32 {
        match self {
            Self::Execute => 1,
            Self::Write => 2,
            Self::Read => 4,
        }
    }
}

/// Полный набор прав `rwxrwxrwx` (`PermissionBits.FULL_PERMISSION_INT`).
pub const FULL_PERMISSION_INT: i32 = 511;

/// Пустой набор прав (`PermissionBits.EMPTY_PERMISSION_INT`).
pub const EMPTY_PERMISSION_INT: i32 = 0;

/// Полный набор прав `rwxrwxrwx` (`PermissionBits.FULL_PERMISSION_BITS`).
pub static FULL_PERMISSION_BITS: GroupedPermissionBits =
    GroupedPermissionBits::new(FULL_PERMISSION_INT);

/// Пустой набор прав (`PermissionBits.EMPTY_PERMISSION_BITS`).
pub static EMPTY_PERMISSION_BITS: GroupedPermissionBits =
    GroupedPermissionBits::new(EMPTY_PERMISSION_INT);

/// Доступ к битам прав (`PermissionBits` Java-оригинала).
///
/// Реализация по умолчанию [`PermissionBits::int_value`] повторяет
/// `IndividualPermissionBits.getIntValue()`: девять вызовов [`Self::bit_value`]
/// в порядке `PermissionAccess::values()` × `PermissionType::values()`.
pub trait PermissionBits: fmt::Debug + Send + Sync {
    /// Значение всех 9 бит в UNIX-стиле (`getIntValue`).
    fn int_value(&self) -> i32 {
        let mut bit_shift = 0_u32;
        let mut permissions = 0_i32;
        for access in PermissionAccess::values() {
            for permission in PermissionType::values() {
                if self.bit_value(access, permission) {
                    permissions |= 1_i32 << bit_shift;
                }
                bit_shift += 1;
            }
        }
        permissions
    }

    /// Установлен ли конкретный бит (`getBitValue`).
    fn bit_value(&self, access: PermissionAccess, permission: PermissionType) -> bool;
}

/// Биты прав, заданные одним UNIX-целым (`GroupedPermissionBits`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct GroupedPermissionBits {
    permissions: i32,
}

impl GroupedPermissionBits {
    /// Создаёт биты из UNIX-целого (`GroupedPermissionBits(int)`).
    #[must_use]
    pub const fn new(permissions: i32) -> Self {
        Self { permissions }
    }
}

impl PermissionBits for GroupedPermissionBits {
    fn int_value(&self) -> i32 {
        self.permissions
    }

    fn bit_value(&self, access: PermissionAccess, permission: PermissionType) -> bool {
        (self.permissions & (permission.as_int() << (access.as_int() * 3))) != 0
    }
}

/// Права файла с маской значимых бит (`FilePermissions` Java-оригинала).
///
/// Возвращает значение прав и маску, сообщающую, какие биты поддерживаются
/// файловой системой; неподдерживаемые биты не должны учитываться.
pub trait FilePermissions: PermissionBits {
    /// Маска значимых бит (`getMask`).
    fn mask(&self) -> &dyn PermissionBits;
}

/// Пустые права: значения 0, маска 0
/// (`FilePermissions.EMPTY_FILE_PERMISSIONS`).
pub static EMPTY_FILE_PERMISSIONS: SimpleFilePermissions = SimpleFilePermissions::with_mask(0, 0);

/// Права файла по умолчанию `rw-r--r--` (644 octal) с полной маской
/// (`FilePermissions.DEFAULT_FILE_PERMISSIONS`).
pub static DEFAULT_FILE_PERMISSIONS: SimpleFilePermissions =
    SimpleFilePermissions::with_mask(420, FULL_PERMISSION_INT);

/// Права каталога по умолчанию `rwxr-xr-x` (755 octal) с полной маской
/// (`FilePermissions.DEFAULT_DIRECTORY_PERMISSIONS`).
pub static DEFAULT_DIRECTORY_PERMISSIONS: SimpleFilePermissions =
    SimpleFilePermissions::with_mask(493, FULL_PERMISSION_INT);

/// Простые права с неизменяемыми значениями и маской
/// (`SimpleFilePermissions` Java-оригинала).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SimpleFilePermissions {
    permissions: i32,
    mask: GroupedPermissionBits,
}

impl SimpleFilePermissions {
    /// Создаёт права с полной маской (`SimpleFilePermissions(int)`).
    #[must_use]
    pub const fn new(permissions: i32) -> Self {
        Self::with_mask(permissions, FULL_PERMISSION_INT)
    }

    /// Создаёт права с маской-целым (`SimpleFilePermissions(int, int)`).
    #[must_use]
    pub const fn with_mask(permissions: i32, mask: i32) -> Self {
        Self { permissions, mask: GroupedPermissionBits::new(mask) }
    }

    /// Создаёт права с произвольной маской
    /// (`SimpleFilePermissions(int, PermissionBits)`).
    #[must_use]
    pub fn with_mask_bits(permissions: i32, mask: &dyn PermissionBits) -> Self {
        Self::with_mask(permissions, mask.int_value())
    }

    /// Снимает снимок значений и маски с любых прав.
    #[must_use]
    pub fn from_permissions(permissions: &dyn FilePermissions) -> Self {
        Self::with_mask(permissions.int_value(), permissions.mask().int_value())
    }

    /// Дополняет права значениями по умолчанию для неподдерживаемых бит
    /// (`SimpleFilePermissions.padPermissions(FilePermissions, FilePermissions)`).
    ///
    /// Маска результата берётся из `default_permissions`.
    #[must_use]
    pub fn pad_permissions(
        permissions: &dyn FilePermissions,
        default_permissions: &dyn FilePermissions,
    ) -> Self {
        let permission_mask = permissions.mask().int_value();
        Self::with_mask(
            (permissions.int_value() & permission_mask)
                | (!permission_mask & default_permissions.int_value()),
            default_permissions.mask().int_value(),
        )
    }

    /// Вариант [`Self::pad_permissions`] над целыми
    /// (`SimpleFilePermissions.padPermissions(int, int, int)`).
    #[must_use]
    pub const fn pad_permissions_int(
        permissions: i32,
        supported_permissions_mask: i32,
        default_permissions: i32,
    ) -> i32 {
        (permissions & supported_permissions_mask)
            | (!supported_permissions_mask & default_permissions)
    }
}

impl PermissionBits for SimpleFilePermissions {
    fn int_value(&self) -> i32 {
        self.permissions
    }

    fn bit_value(&self, access: PermissionAccess, permission: PermissionType) -> bool {
        (self.permissions & (permission.as_int() << (access.as_int() * 3))) != 0
    }
}

impl FilePermissions for SimpleFilePermissions {
    fn mask(&self) -> &dyn PermissionBits {
        &self.mask
    }
}

/// Форматирует права в строку как `AbstractFile.getPermissionsString`.
///
/// Первый символ — `l` для символической ссылки, `d` для каталога, `-` иначе;
/// затем до трёх троек `rwx` для `user`/`group`/`other`. Тройка `user`
/// выводится всегда, `group` и `other` — только если маска прав содержит хотя
/// бы один бит соответствующей тройки.
#[must_use]
pub fn format_permissions(
    permissions: &dyn FilePermissions,
    directory: bool,
    symlink: bool,
) -> String {
    let supported_permissions = permissions.mask().int_value();
    let mut result = String::new();
    result.push(if symlink {
        'l'
    } else if directory {
        'd'
    } else {
        '-'
    });
    let permission_bits = permissions.int_value();
    let mut bit_shift = PermissionAccess::User.as_int() * 3;
    for access in PermissionAccess::reverse_values() {
        if access == PermissionAccess::User || (supported_permissions & (7_i32 << bit_shift)) != 0 {
            for permission in PermissionType::reverse_values() {
                if (permission_bits & (permission.as_int() << bit_shift)) == 0 {
                    result.push('-');
                } else {
                    result.push(match permission {
                        PermissionType::Read => 'r',
                        PermissionType::Write => 'w',
                        PermissionType::Execute => 'x',
                    });
                }
            }
        }
        bit_shift -= 3;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug)]
    struct IndividualBits {
        permissions: i32,
    }

    impl PermissionBits for IndividualBits {
        fn bit_value(&self, access: PermissionAccess, permission: PermissionType) -> bool {
            (self.permissions & (permission.as_int() << (access.as_int() * 3))) != 0
        }
    }

    #[test]
    fn permission_access__values_and_ints__match_java_order() {
        assert_eq!(
            PermissionAccess::values(),
            [PermissionAccess::Other, PermissionAccess::Group, PermissionAccess::User]
        );
        assert_eq!(
            PermissionAccess::reverse_values(),
            [PermissionAccess::User, PermissionAccess::Group, PermissionAccess::Other]
        );
        assert_eq!(PermissionAccess::Other.as_int(), 0);
        assert_eq!(PermissionAccess::Group.as_int(), 1);
        assert_eq!(PermissionAccess::User.as_int(), 2);
    }

    #[test]
    fn permission_type__values_and_ints__match_java_order() {
        assert_eq!(
            PermissionType::values(),
            [PermissionType::Execute, PermissionType::Write, PermissionType::Read]
        );
        assert_eq!(
            PermissionType::reverse_values(),
            [PermissionType::Read, PermissionType::Write, PermissionType::Execute]
        );
        assert_eq!(PermissionType::Execute.as_int(), 1);
        assert_eq!(PermissionType::Write.as_int(), 2);
        assert_eq!(PermissionType::Read.as_int(), 4);
    }

    #[test]
    fn permission_bits__all_combinations__int_and_bit_agree() {
        for permissions in 0..=FULL_PERMISSION_INT {
            let grouped = GroupedPermissionBits::new(permissions);
            let individual = IndividualBits { permissions };
            assert_eq!(grouped.int_value(), permissions);
            assert_eq!(
                individual.int_value(),
                permissions,
                "individual default for {permissions:o}"
            );

            let mut bit_shift = 0;
            for access in PermissionAccess::values() {
                for permission in PermissionType::values() {
                    let expected = (permissions & (1 << bit_shift)) != 0;
                    assert_eq!(grouped.bit_value(access, permission), expected);
                    assert_eq!(individual.bit_value(access, permission), expected);
                    bit_shift += 1;
                }
            }
        }
    }

    #[test]
    fn grouped_permission_bits__extra_high_bits__kept_in_int_but_not_queried() {
        let bits = GroupedPermissionBits::new(0o1000);
        assert_eq!(bits.int_value(), 0o1000);
        for access in PermissionAccess::values() {
            for permission in PermissionType::values() {
                assert!(!bits.bit_value(access, permission));
            }
        }
        assert_eq!(GroupedPermissionBits::default().int_value(), 0);
    }

    #[test]
    fn simple_file_permissions__constructors__keep_int_and_mask() {
        let full = SimpleFilePermissions::new(0o644);
        assert_eq!(full.int_value(), 420);
        assert_eq!(full.mask().int_value(), FULL_PERMISSION_INT);
        assert!(full.bit_value(PermissionAccess::User, PermissionType::Read));
        assert!(!full.bit_value(PermissionAccess::User, PermissionType::Execute));

        let masked = SimpleFilePermissions::with_mask(0o600, 0o700);
        assert_eq!(masked.int_value(), 0o600);
        assert_eq!(masked.mask().int_value(), 0o700);

        let mask_bits = GroupedPermissionBits::new(0o400);
        let from_bits = SimpleFilePermissions::with_mask_bits(0o755, &mask_bits);
        assert_eq!(from_bits.mask().int_value(), 0o400);

        let snapshot = SimpleFilePermissions::from_permissions(&masked);
        assert_eq!(snapshot, masked);
    }

    #[test]
    fn file_permissions__constants__match_java_values() {
        assert_eq!(FULL_PERMISSION_INT, 511);
        assert_eq!(EMPTY_PERMISSION_INT, 0);
        assert_eq!(FULL_PERMISSION_BITS.int_value(), 511);
        assert_eq!(EMPTY_PERMISSION_BITS.int_value(), 0);
        assert_eq!(EMPTY_FILE_PERMISSIONS.int_value(), 0);
        assert_eq!(EMPTY_FILE_PERMISSIONS.mask().int_value(), 0);
        assert_eq!(DEFAULT_FILE_PERMISSIONS.int_value(), 420);
        assert_eq!(DEFAULT_FILE_PERMISSIONS.mask().int_value(), 511);
        assert_eq!(DEFAULT_DIRECTORY_PERMISSIONS.int_value(), 493);
        assert_eq!(DEFAULT_DIRECTORY_PERMISSIONS.mask().int_value(), 511);
    }

    #[test]
    fn pad_permissions__source_and_defaults__merge_masked_bits() {
        let cases: [(&dyn FilePermissions, &dyn FilePermissions, i32, i32, i32); 7] = [
            (
                &SimpleFilePermissions::new(0o755),
                &SimpleFilePermissions::new(0o644),
                0o755,
                0o777,
                0o755,
            ),
            (
                &SimpleFilePermissions::with_mask(0o700, 0),
                &SimpleFilePermissions::new(0o644),
                0o644,
                0o777,
                0o644,
            ),
            (
                &SimpleFilePermissions::with_mask(0o777, 0o700),
                &SimpleFilePermissions::new(0o644),
                0o744,
                0o777,
                0o744,
            ),
            (
                &SimpleFilePermissions::with_mask(0o600, 0o200),
                &SimpleFilePermissions::new(0o644),
                0o644,
                0o777,
                0o644,
            ),
            (
                &SimpleFilePermissions::new(0o755),
                &SimpleFilePermissions::with_mask(0o755, 0o700),
                0o755,
                0o700,
                0o755,
            ),
            (
                &SimpleFilePermissions::with_mask(0o755, 0o400),
                &SimpleFilePermissions::with_mask(0o600, 0o700),
                0o600,
                0o700,
                0o600,
            ),
            (
                &SimpleFilePermissions::with_mask(0o444, 0o200),
                &SimpleFilePermissions::new(0o755),
                0o555,
                0o777,
                0o555,
            ),
        ];
        for (source, default, expected_int, expected_mask, expected_int_overload) in cases {
            let padded = SimpleFilePermissions::pad_permissions(source, default);
            assert_eq!(padded.int_value(), expected_int);
            assert_eq!(padded.mask().int_value(), expected_mask);
            assert_eq!(
                SimpleFilePermissions::pad_permissions_int(
                    source.int_value(),
                    source.mask().int_value(),
                    default.int_value(),
                ),
                expected_int_overload
            );
        }
    }

    #[test]
    fn format_permissions__prefix_mask_and_bits__match_java_examples() {
        let full = SimpleFilePermissions::new(0o755);
        assert_eq!(format_permissions(&full, false, false), "-rwxr-xr-x");
        assert_eq!(format_permissions(&full, true, false), "drwxr-xr-x");
        assert_eq!(format_permissions(&full, false, true), "lrwxr-xr-x");
        let empty = SimpleFilePermissions::with_mask(0, 0);
        assert_eq!(format_permissions(&empty, false, false), "----");
        assert_eq!(format_permissions(&empty, true, false), "d---");
        let user_only = SimpleFilePermissions::with_mask(0o644, 0o700);
        assert_eq!(format_permissions(&user_only, false, false), "-rw-");
        let windows_write = SimpleFilePermissions::with_mask(0o200, 0o200);
        assert_eq!(format_permissions(&windows_write, false, false), "--w-");
    }
}
