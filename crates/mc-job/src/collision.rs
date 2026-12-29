//! Проверка коллизий источника и приёмника (`FileCollisionChecker`).

use mc_vfs::FileHandle;

/// Тип коллизии между исходным и целевым файлом (`FileCollisionChecker`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum FileCollision {
    /// Коллизий нет (`NO_COLLISION = 0`).
    None = 0,
    /// Приёмник уже существует и не является каталогом
    /// (`DESTINATION_FILE_ALREADY_EXISTS = 1`).
    DestinationFileAlreadyExists = 1,
    /// Источник и приёмник — один и тот же файл по каноническому пути
    /// (`SAME_SOURCE_AND_DESTINATION = 2`).
    SameSourceAndDestination = 2,
    /// Источник — просматриваемый каталог/архив, содержащий приёмник
    /// (`SOURCE_PARENT_OF_DESTINATION = 3`).
    SourceParentOfDestination = 3,
}

impl FileCollision {
    /// Числовой код коллизии, как константы Java-оригинала.
    #[must_use]
    pub const fn code(self) -> i32 {
        self as i32
    }

    /// Восстанавливает коллизию по числовому коду.
    #[must_use]
    pub const fn from_code(code: i32) -> Option<Self> {
        match code {
            0 => Some(Self::None),
            1 => Some(Self::DestinationFileAlreadyExists),
            2 => Some(Self::SameSourceAndDestination),
            3 => Some(Self::SourceParentOfDestination),
            _ => None,
        }
    }

    /// Имя константы Java-оригинала.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "NO_COLLISION",
            Self::DestinationFileAlreadyExists => "DESTINATION_FILE_ALREADY_EXISTS",
            Self::SameSourceAndDestination => "SAME_SOURCE_AND_DESTINATION",
            Self::SourceParentOfDestination => "SOURCE_PARENT_OF_DESTINATION",
        }
    }
}

/// Проверяет коллизию между `source` и `dest` (`checkForCollision`).
///
/// Порядок проверок как в Java-оригинале: совпадение канонических путей,
/// затем «источник — предок приёмника», затем существующий файл-приёмник.
/// `source == None` проверяет только существование приёмника.
#[must_use]
pub fn check_for_collision(source: Option<&FileHandle>, dest: &FileHandle) -> FileCollision {
    if let Some(source) = source {
        if dest.equals_canonical(source) {
            return FileCollision::SameSourceAndDestination;
        }
        if source.is_parent_of(dest) {
            return FileCollision::SourceParentOfDestination;
        }
    }
    if dest.exists() && !dest.is_directory() {
        return FileCollision::DestinationFileAlreadyExists;
    }
    FileCollision::None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_and_from_code__constants__round_trip() {
        let all = [
            FileCollision::None,
            FileCollision::DestinationFileAlreadyExists,
            FileCollision::SameSourceAndDestination,
            FileCollision::SourceParentOfDestination,
        ];
        for (index, collision) in all.into_iter().enumerate() {
            assert_eq!(collision.code(), i32::try_from(index).expect("code"));
            assert_eq!(FileCollision::from_code(collision.code()), Some(collision));
        }
        assert_eq!(FileCollision::from_code(-1), None);
        assert_eq!(FileCollision::from_code(4), None);
    }

    #[test]
    fn as_str__every_variant__matches_java_constant_name() {
        assert_eq!(FileCollision::None.as_str(), "NO_COLLISION");
        assert_eq!(
            FileCollision::DestinationFileAlreadyExists.as_str(),
            "DESTINATION_FILE_ALREADY_EXISTS"
        );
        assert_eq!(FileCollision::SameSourceAndDestination.as_str(), "SAME_SOURCE_AND_DESTINATION");
        assert_eq!(
            FileCollision::SourceParentOfDestination.as_str(),
            "SOURCE_PARENT_OF_DESTINATION"
        );
    }
}
