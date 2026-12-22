use alloc::string::String;

use crate::literals::s;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ProtocolVersion {
    pub protocol: i32,
    pub canonical_name: &'static str,
}

impl ProtocolVersion {
    pub fn parse(version: &str) -> Result<Self, String> {
        let (protocol, canonical_name) = match version.trim() {
            "1.20" | "1.20.1" => (763, "1.20.1"),
            "1.20.2" => (764, "1.20.2"),
            "1.20.3" | "1.20.4" => (765, "1.20.4"),
            "1.20.5" | "1.20.6" => (766, "1.20.6"),
            "1.21" | "1.21.1" => (767, "1.21.1"),
            "1.21.2" | "1.21.3" => (768, "1.21.3"),
            "1.21.4" => (769, "1.21.4"),
            "1.21.5" => (770, "1.21.5"),
            "1.21.6" => (771, "1.21.6"),
            "1.21.7" | "1.21.8" => (772, "1.21.8"),
            "1.21.9" | "1.21.10" => (773, "1.21.10"),
            "1.21.11" => (774, "1.21.11"),
            "26.1" | "26.1.1" | "26.1.2" => (775, "26.1.2"),
            "26.2" => (776, "26.2"),
            "26.3" => (777, "26.3"),
            _ => return Err(String::from(s!("不支援的版本 (僅支援 1.20 ~ 26.3)"))),
        };
        Ok(Self {
            protocol,
            canonical_name,
        })
    }

    pub fn has_configuration_state(self) -> bool {
        self.protocol >= 764
    }
    pub fn has_new_player_position_and_flags(self) -> bool {
        self.protocol >= 768
    }
    pub fn has_client_tick_end(self) -> bool {
        self.protocol >= 768
    }
    pub fn has_player_loaded(self) -> bool {
        self.protocol >= 769
    }

    #[cfg(test)]
    pub fn all_protocols() -> &'static [i32] {
        &[
            763, 764, 765, 766, 767, 768, 769, 770, 771, 772, 773, 774, 775, 776, 777,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_all_versions_parse() {
        for (s, p) in [
            ("1.20", 763),
            ("1.20.1", 763),
            ("1.20.2", 764),
            ("1.20.4", 765),
            ("1.20.6", 766),
            ("1.21.1", 767),
            ("1.21.3", 768),
            ("1.21.4", 769),
            ("1.21.5", 770),
            ("1.21.6", 771),
            ("1.21.8", 772),
            ("1.21.10", 773),
            ("1.21.11", 774),
            ("26.1.2", 775),
            ("26.2", 776),
            ("26.3", 777),
        ] {
            assert_eq!(ProtocolVersion::parse(s).unwrap().protocol, p);
        }
        assert!(ProtocolVersion::parse("1.19.4").is_err());
        assert!(ProtocolVersion::parse("26.4").is_err());
    }
}
