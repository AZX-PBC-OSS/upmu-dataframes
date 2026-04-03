pub const PROTOCOL_VERSION: u8 = 2;
pub const SYNC_LEAD: u8 = 0xAA;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum FrameType {
    Data = 0,
    Header = 1,
    Cfg1 = 2,
    Cfg2 = 3,
    Command = 4,
    Cfg3 = 5,
}

impl FrameType {
    pub fn from_u8(val: u8) -> Option<Self> {
        match val {
            0 => Some(FrameType::Data),
            1 => Some(FrameType::Header),
            2 => Some(FrameType::Cfg1),
            3 => Some(FrameType::Cfg2),
            4 => Some(FrameType::Command),
            5 => Some(FrameType::Cfg3),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct SyncWord(pub u16);

impl SyncWord {
    pub fn new(frame_type: FrameType, version: u8) -> Self {
        let ft = (frame_type as u8) << 4;
        let ver = version & 0x0F;
        Self(((SYNC_LEAD as u16) << 8) | (ft | ver) as u16)
    }

    pub fn to_bytes(&self) -> [u8; 2] {
        [(self.0 >> 8) as u8, self.0 as u8]
    }

    pub fn frame_type(&self) -> Option<FrameType> {
        let byte1 = ((self.0 >> 8) & 0xFF) as u8;
        if byte1 != SYNC_LEAD {
            return None;
        }
        let byte2 = self.0 as u8;
        let ft = (byte2 >> 4) & 0x0F;
        FrameType::from_u8(ft)
    }

    pub fn version(&self) -> u8 {
        let byte2 = self.0 as u8;
        byte2 & 0x0F
    }

    pub fn to_u16(&self) -> u16 {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_frame_type_from_u8_valid() {
        assert_eq!(FrameType::from_u8(0), Some(FrameType::Data));
        assert_eq!(FrameType::from_u8(1), Some(FrameType::Header));
        assert_eq!(FrameType::from_u8(2), Some(FrameType::Cfg1));
        assert_eq!(FrameType::from_u8(3), Some(FrameType::Cfg2));
        assert_eq!(FrameType::from_u8(4), Some(FrameType::Command));
        assert_eq!(FrameType::from_u8(5), Some(FrameType::Cfg3));
    }

    #[test]
    fn test_frame_type_from_u8_invalid() {
        assert_eq!(FrameType::from_u8(6), None);
        assert_eq!(FrameType::from_u8(255), None);
    }

    #[test]
    fn test_sync_word_new() {
        let sync = SyncWord::new(FrameType::Data, PROTOCOL_VERSION);
        assert_eq!(sync.frame_type(), Some(FrameType::Data));
        assert_eq!(sync.version(), PROTOCOL_VERSION);
    }

    #[test]
    fn test_sync_word_to_bytes() {
        let sync = SyncWord::new(FrameType::Data, 2);
        let bytes = sync.to_bytes();
        assert_eq!(bytes[0], SYNC_LEAD);
    }

    #[test]
    fn test_sync_word_invalid_frame_type() {
        let sync = SyncWord(0x00FF);
        assert_eq!(sync.frame_type(), None);
    }

    #[test]
    fn test_sync_word_all_frame_types() {
        let ft_types = [
            (FrameType::Data, 0xAA00),
            (FrameType::Header, 0xAA10),
            (FrameType::Cfg1, 0xAA20),
            (FrameType::Cfg2, 0xAA30),
            (FrameType::Command, 0xAA40),
            (FrameType::Cfg3, 0xAA50),
        ];
        for (ft, expected) in ft_types {
            let sync = SyncWord::new(ft, 0);
            assert_eq!(sync.to_u16(), expected, "FrameType {:?}", ft);
            assert_eq!(sync.frame_type(), Some(ft));
        }
    }

    #[test]
    fn test_sync_word_version_masking() {
        let sync = SyncWord::new(FrameType::Data, 0xFF);
        assert_eq!(sync.version(), 0x0F);
        assert_eq!(sync.to_u16() & 0x0F, 0x0F);
    }

    #[test]
    fn test_sync_word_version_zero() {
        let sync = SyncWord::new(FrameType::Data, 0);
        assert_eq!(sync.version(), 0);
    }

    #[test]
    fn test_sync_word_version_masks_upper_bits() {
        let sync = SyncWord::new(FrameType::Data, 0x1F);
        assert_eq!(sync.version(), 0x0F);
    }

    #[test]
    fn test_sync_word_to_bytes_roundtrip() {
        for ft in [FrameType::Data, FrameType::Cfg2, FrameType::Header] {
            let sync = SyncWord::new(ft, 2);
            let bytes = sync.to_bytes();
            let reconstructed = SyncWord(((bytes[0] as u16) << 8) | (bytes[1] as u16));
            assert_eq!(reconstructed.frame_type(), Some(ft));
            assert_eq!(reconstructed.version(), 2);
        }
    }

    #[test]
    fn test_sync_word_invalid_sync_byte() {
        let sync = SyncWord(0xBB00);
        assert_eq!(sync.frame_type(), None);
    }
}
